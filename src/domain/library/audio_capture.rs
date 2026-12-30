use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, SampleFormat, Stream, StreamConfig};
use ringbuf::traits::{Consumer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::core::config::settings::Settings;
use crate::core::error::{MeloError, MeloResult};
use crate::domain::library::landmark::{
    LandmarkIndexManager, MIN_MATCH_ALIGNED_VOTES, RecognizeMatchItem,
};

#[cfg(test)]
mod tests;

/// 实时听歌识曲渐进试探时间点（秒）：满 4s / 8s / 12s 自动试探匹配，高置信命中即提前结束。
pub const LIVE_PROBE_CHECKPOINTS_SECS: &[f64] = &[4.0, 8.0, 12.0];

/// 早停高置信度门槛（避免 4s 误判，命中后立即结束采集返回结果）。
pub const EARLY_STOP_MIN_CONFIDENCE: f64 = 0.35;

/// 早停最低对齐票数门槛。
pub const EARLY_STOP_MIN_VOTES: u32 = 12;

/// 最终结束时的有效命中置信度门槛。
pub const FINAL_MATCH_MIN_CONFIDENCE: f64 = 0.18;

/// 默认最大监听时长（秒）。
pub const DEFAULT_LIVE_MAX_SECONDS: u8 = 15;

/// 允许设置的最大监听时长上限（秒）。
const MAX_LIVE_SECONDS_LIMIT: u8 = 25;

/// 本机可用于听歌识曲的音频采集设备信息。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct CaptureDeviceInfo {
    /// 稳定设备标识（`loopback:<name>` 或 `input:<name>`）。
    pub id: String,
    /// 设备展示名称。
    pub name: String,
    /// 是否为系统音频环回（Loopback / `.monitor`）采集源。
    pub is_loopback: bool,
    /// 是否为系统默认输入/环回设备。
    pub is_default: bool,
    /// 推荐采样率（Hz）。
    pub sample_rate: u32,
    /// 声道数。
    pub channels: u16,
}

/// 本机采集设备清单与分平台能力说明响应。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct CaptureDevicesResponse {
    /// 当前后端操作系统平台（`windows` / `linux` / `macos` / `other`）。
    pub platform: String,
    /// 当前平台是否存在可直接使用的系统音频环回设备。
    pub loopback_supported: bool,
    /// 分平台系统声音采集引导说明（如 macOS 提示安装 BlackHole，或 Linux 提示选择 `.monitor` 源）。
    pub loopback_hint: String,
    /// 可用音频采集设备列表（Loopback 设备排前）。
    pub devices: Vec<CaptureDeviceInfo>,
}

/// 启动本机实时听歌识曲请求参数。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct LiveRecognizeStartOptions {
    /// 指定采集设备 ID（省略时按 `prefer_loopback` 自动挑选最佳设备）。
    #[serde(default)]
    pub device_id: Option<String>,
    /// 未指定 `device_id` 时是否优先尝试系统音频环回设备（默认 `true`）。
    #[serde(default = "default_true")]
    pub prefer_loopback: bool,
    /// 最大监听时长（秒，范围 4..=25，默认 15）。
    #[serde(default)]
    pub max_seconds: Option<u8>,
    /// 最多返回的曲库候选数量（默认 5）。
    #[serde(default)]
    pub top_k: Option<usize>,
}

use crate::core::util::default_true;

/// 本机实时听歌识曲会话状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum LiveRecognizeStatus {
    Idle,
    Listening,
    Matched,
    NoMatch,
    Cancelled,
    Error,
}

/// 本机实时听歌识曲会话进度与结果快照。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct LiveRecognizeSnapshot {
    /// 会话唯一 ID。
    pub session_id: String,
    /// 当前状态。
    pub status: LiveRecognizeStatus,
    /// 正在使用的采集设备名称。
    pub device_name: Option<String>,
    /// 是否正在通过系统音频环回采集。
    pub is_loopback: bool,
    /// 已监听时长（秒）。
    pub elapsed_seconds: f64,
    /// 最大监听时长上限（秒）。
    pub max_seconds: u8,
    /// 实时输入音量电平（RMS 归一化 `0.0..=1.0`，供前端渲染声波动画）。
    pub input_level: f32,
    /// 已执行的渐进试探匹配次数（对应 4s / 8s / 12s / 结束点）。
    pub probe_count: u8,
    /// 命中候选列表（按置信度降序）。
    pub matches: Vec<RecognizeMatchItem>,
    /// 错误信息（仅 `status == error` 时存在）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// 判断设备名是否属于系统环回/虚拟环回设备（适用于 Linux `.monitor` 与 macOS BlackHole/Loopback）。
pub(crate) fn is_monitor_or_virtual_loopback_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains(".monitor")
        || lower.contains("monitor of")
        || lower.contains("loopback")
        || lower.contains("blackhole")
        || lower.contains("soundflower")
        || lower.contains("stereo mix")
        || lower.contains("立体声混音")
}

/// 判断当前试探阶段是否达到高置信早停门槛。
pub(crate) fn should_early_stop(matches: &[RecognizeMatchItem]) -> bool {
    matches.first().is_some_and(|top| {
        top.confidence >= EARLY_STOP_MIN_CONFIDENCE && top.aligned_votes >= EARLY_STOP_MIN_VOTES
    })
}

/// 判断最终结束阶段是否视为有效命中。
pub(crate) fn has_final_match(matches: &[RecognizeMatchItem]) -> bool {
    matches.first().is_some_and(|top| {
        top.confidence >= FINAL_MATCH_MIN_CONFIDENCE && top.aligned_votes >= MIN_MATCH_ALIGNED_VOTES
    })
}

/// 枚举当前 daemon 宿主机器上可用的音频采集与系统音频环回设备。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `CaptureDevicesResponse`：设备清单与分平台能力说明
pub fn list_capture_devices() -> CaptureDevicesResponse {
    let host = cpal::default_host();
    let mut devices = Vec::new();

    // Windows 下 WASAPI 支持直接对输出设备开启 Loopback 输入流
    #[cfg(target_os = "windows")]
    {
        let default_out_name = host
            .default_output_device()
            .and_then(|d| d.description().ok())
            .map(|d| d.name().to_string());
        if let Ok(outputs) = host.output_devices() {
            for dev in outputs {
                let Ok(desc) = dev.description() else {
                    continue;
                };
                let Ok(cfg) = dev.default_output_config() else {
                    continue;
                };
                let name = desc.name().to_string();
                let is_default = default_out_name.as_deref() == Some(name.as_str());
                devices.push(CaptureDeviceInfo {
                    id: format!("loopback:{name}"),
                    name: format!("{name}（系统声音 Loopback）"),
                    is_loopback: true,
                    is_default,
                    sample_rate: cfg.sample_rate(),
                    channels: cfg.channels(),
                });
            }
        }
    }

    let default_in_name = host
        .default_input_device()
        .and_then(|d| d.description().ok())
        .map(|d| d.name().to_string());

    if let Ok(inputs) = host.input_devices() {
        for dev in inputs {
            let Ok(desc) = dev.description() else {
                continue;
            };
            let Ok(cfg) = dev.default_input_config() else {
                continue;
            };
            let name = desc.name().to_string();
            let is_loopback = is_monitor_or_virtual_loopback_name(&name);
            let is_default = default_in_name.as_deref() == Some(name.as_str());
            devices.push(CaptureDeviceInfo {
                id: format!("input:{name}"),
                name,
                is_loopback,
                is_default,
                sample_rate: cfg.sample_rate(),
                channels: cfg.channels(),
            });
        }
    }

    // Loopback 设备与默认设备排前
    devices.sort_by(|a, b| {
        b.is_loopback
            .cmp(&a.is_loopback)
            .then_with(|| b.is_default.cmp(&a.is_default))
            .then_with(|| a.name.cmp(&b.name))
    });

    let loopback_supported = devices.iter().any(|d| d.is_loopback);
    let (platform, loopback_hint) = platform_loopback_guidance(loopback_supported);

    CaptureDevicesResponse {
        platform: platform.to_string(),
        loopback_supported,
        loopback_hint,
        devices,
    }
}

fn platform_loopback_guidance(loopback_supported: bool) -> (&'static str, String) {
    #[cfg(target_os = "windows")]
    {
        let hint = if loopback_supported {
            "Windows 已通过 WASAPI Loopback 自动发现系统声音环回设备，可直接识别本机播放中的音频。"
                .to_string()
        } else {
            "未检测到可用输出设备，请确认系统音频服务正常或改用麦克风/上传片段识曲。".to_string()
        };
        ("windows", hint)
    }
    #[cfg(target_os = "linux")]
    {
        let hint = if loopback_supported {
            "Linux 已检测到 PipeWire/PulseAudio Monitor 监听源，可直接抓取系统播放声音。"
                .to_string()
        } else {
            "未自动发现 .monitor 监听源；可在桌面混音器启用 Monitor 或直接选择麦克风设备识曲。"
                .to_string()
        };
        ("linux", hint)
    }
    #[cfg(target_os = "macos")]
    {
        let hint = if loopback_supported {
            "检测到虚拟环回音频设备（如 BlackHole），可直接用于识别本机系统声音。".to_string()
        } else {
            "macOS 原生输入不包含系统内录，如需直接抓取系统声音请安装免费虚拟声卡 BlackHole；当前可直接用麦克风或上传片段识曲。"
                .to_string()
        };
        ("macos", hint)
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        let _ = loopback_supported;
        (
            "other",
            "当前平台请使用可用麦克风设备或上传音频片段进行识曲。".to_string(),
        )
    }
}

/// 采集回调与识曲协程共享的轻量控制状态（实时 PCM 经无锁 SPSC `ringbuf` 传递，避免音频回调内加锁或分配）。
struct SharedCaptureState {
    /// 最近一帧回调的 RMS 音量电平（按 `f32::to_bits()` 原子存储，音频回调无锁更新）。
    latest_rms_bits: AtomicU32,
    /// 流错误回调写入的故障原因（仅异常路径触发，不在正常实时采样路径上）。
    stream_error: Mutex<Option<String>>,
}

impl SharedCaptureState {
    fn new() -> Self {
        Self {
            latest_rms_bits: AtomicU32::new(0.0f32.to_bits()),
            stream_error: Mutex::new(None),
        }
    }

    fn store_rms(&self, rms: f32) {
        self.latest_rms_bits.store(rms.to_bits(), Ordering::Relaxed);
    }

    fn load_rms(&self) -> f32 {
        f32::from_bits(self.latest_rms_bits.load(Ordering::Relaxed))
    }

    fn set_error(&self, err: String) {
        if let Ok(mut guard) = self.stream_error.lock() {
            *guard = Some(err);
        }
    }

    fn take_error(&self) -> Option<String> {
        self.stream_error.lock().ok().and_then(|g| g.clone())
    }
}

/// 采集流就绪后通过 oneshot 传回异步会话的元数据与无锁消费端。
struct ReadyCaptureHandle {
    device_name: String,
    is_loopback: bool,
    sample_rate: u32,
    consumer: HeapCons<f32>,
}

/// 本机实时听歌识曲会话管理器（单活跃会话，支持 4s/8s/12s 渐进早停与随时取消）。
#[derive(Clone, Default)]
pub struct LiveRecognizeManager {
    state: Arc<Mutex<LiveManagerState>>,
}

#[derive(Default)]
struct LiveManagerState {
    active_stop: Option<Arc<AtomicBool>>,
    snapshot: Option<LiveRecognizeSnapshot>,
}

impl LiveRecognizeManager {
    /// 创建新的本机实时听歌识曲管理器。
    pub fn new() -> Self {
        Self::default()
    }

    /// 获取当前或最近一次实时识曲会话快照。
    pub fn snapshot(&self) -> LiveRecognizeSnapshot {
        self.state
            .lock()
            .ok()
            .and_then(|g| g.snapshot.clone())
            .unwrap_or_else(|| LiveRecognizeSnapshot {
                session_id: String::new(),
                status: LiveRecognizeStatus::Idle,
                device_name: None,
                is_loopback: false,
                elapsed_seconds: 0.0,
                max_seconds: DEFAULT_LIVE_MAX_SECONDS,
                input_level: 0.0,
                probe_count: 0,
                matches: Vec::new(),
                error: None,
            })
    }

    /// 请求停止当前正在监听的实时识曲会话。
    pub fn stop(&self) -> bool {
        let guard = match self.state.lock() {
            Ok(g) => g,
            Err(_) => return false,
        };
        if let Some(flag) = &guard.active_stop {
            flag.store(true, Ordering::SeqCst);
            return true;
        }
        false
    }

    /// 启动一次新的本机实时听歌识曲会话（若已有会话在监听会先自动停止）。
    ///
    /// # 参数
    /// - `settings`：应用配置
    /// - `landmark_manager`：Landmark 倒排索引管理器
    /// - `options`：采集设备与监听时长配置
    ///
    /// # 返回值
    /// - `MeloResult<LiveRecognizeSnapshot>`：初始监听快照
    pub fn start(
        &self,
        settings: Settings,
        landmark_manager: LandmarkIndexManager,
        options: LiveRecognizeStartOptions,
    ) -> MeloResult<LiveRecognizeSnapshot> {
        // 先终止可能仍在运行的旧会话
        self.stop();

        let max_seconds = options
            .max_seconds
            .unwrap_or(DEFAULT_LIVE_MAX_SECONDS)
            .clamp(4, MAX_LIVE_SECONDS_LIMIT);
        let top_k = options.top_k.unwrap_or(5).clamp(1, 20);
        let (device_name, is_loopback) =
            resolve_selected_device_preview(options.device_id.as_deref(), options.prefer_loopback)?;

        let session_id = Uuid::new_v4().to_string();
        let stop_flag = Arc::new(AtomicBool::new(false));
        let snapshot = LiveRecognizeSnapshot {
            session_id: session_id.clone(),
            status: LiveRecognizeStatus::Listening,
            device_name: Some(device_name.clone()),
            is_loopback,
            elapsed_seconds: 0.0,
            max_seconds,
            input_level: 0.0,
            probe_count: 0,
            matches: Vec::new(),
            error: None,
        };

        {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            guard.active_stop = Some(Arc::clone(&stop_flag));
            guard.snapshot = Some(snapshot.clone());
        }

        let manager = self.clone();
        let device_id = options.device_id.clone();
        let prefer_loopback = options.prefer_loopback;

        tokio::spawn(async move {
            manager
                .run_live_session(
                    session_id,
                    settings,
                    landmark_manager,
                    device_id,
                    prefer_loopback,
                    max_seconds,
                    top_k,
                    stop_flag,
                )
                .await;
        });

        Ok(snapshot)
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_live_session(
        &self,
        session_id: String,
        settings: Settings,
        landmark_manager: LandmarkIndexManager,
        device_id: Option<String>,
        prefer_loopback: bool,
        max_seconds: u8,
        top_k: usize,
        stop_flag: Arc<AtomicBool>,
    ) {
        let shared = Arc::new(SharedCaptureState::new());

        let thread_stop = Arc::clone(&stop_flag);
        let thread_shared = Arc::clone(&shared);
        let (ready_tx, ready_rx) =
            tokio::sync::oneshot::channel::<MeloResult<ReadyCaptureHandle>>();

        // cpal::Stream 非 Send，因此放在专用轻量线程内托管其生命周期，直到 stop_flag 置位即刻 Drop 释放声卡
        let capture_thread = std::thread::Builder::new()
            .name("melo-live-capture".to_string())
            .spawn(move || {
                match open_cpal_capture_stream(
                    device_id.as_deref(),
                    prefer_loopback,
                    Arc::clone(&thread_shared),
                ) {
                    Ok((stream, handle)) => {
                        if let Err(err) = stream.play() {
                            let _ = ready_tx.send(Err(MeloError::Message(format!(
                                "capture_stream_play_failed: {err}"
                            ))));
                            return;
                        }
                        let _ = ready_tx.send(Ok(handle));
                        while !thread_stop.load(Ordering::Relaxed) {
                            std::thread::sleep(Duration::from_millis(50));
                        }
                        drop(stream);
                    }
                    Err(err) => {
                        let _ = ready_tx.send(Err(err));
                    }
                }
            });

        if let Err(err) = capture_thread {
            self.finish_session(
                &session_id,
                LiveRecognizeStatus::Error,
                Vec::new(),
                Some(err.to_string()),
            );
            return;
        }

        let (sample_rate, mut consumer) = match ready_rx.await {
            Ok(Ok(handle)) => {
                self.update_session(&session_id, |snap| {
                    snap.device_name = Some(handle.device_name);
                    snap.is_loopback = handle.is_loopback;
                });
                (handle.sample_rate, handle.consumer)
            }
            Ok(Err(err)) => {
                stop_flag.store(true, Ordering::SeqCst);
                self.finish_session(
                    &session_id,
                    LiveRecognizeStatus::Error,
                    Vec::new(),
                    Some(err.to_string()),
                );
                return;
            }
            Err(_) => {
                stop_flag.store(true, Ordering::SeqCst);
                self.finish_session(
                    &session_id,
                    LiveRecognizeStatus::Error,
                    Vec::new(),
                    Some("capture_thread_aborted".to_string()),
                );
                return;
            }
        };

        // 消费者独占累积缓冲（上限保护：最多缓存 30 秒原采样率单声道样本），彻底免锁
        let max_samples = (sample_rate.max(1) as usize) * 30;
        let mut mono_samples = Vec::with_capacity(
            ((usize::from(max_seconds) + 2) * (sample_rate as usize)).min(max_samples),
        );

        let started = Instant::now();
        let max_dur = f64::from(max_seconds);
        let mut next_checkpoint_idx = 0usize;
        let mut latest_matches: Vec<RecognizeMatchItem> = Vec::new();

        loop {
            tokio::time::sleep(Duration::from_millis(200)).await;
            let elapsed = started.elapsed().as_secs_f64();

            // 从无锁环形缓冲排空新采集的单声道样本
            if mono_samples.len() < max_samples {
                let remain = max_samples - mono_samples.len();
                mono_samples.extend(consumer.pop_iter().take(remain));
            } else {
                // 已达 30 秒上限，丢弃后续样本防止环形缓冲堆积
                for _ in consumer.pop_iter() {}
            }

            let rms = shared.load_rms();
            let stream_err = shared.take_error();
            let pcm_len = mono_samples.len();

            self.update_session(&session_id, |snap| {
                snap.elapsed_seconds = (elapsed * 10.0).round() / 10.0;
                snap.input_level = rms;
            });

            if let Some(err) = stream_err {
                stop_flag.store(true, Ordering::SeqCst);
                self.finish_session(
                    &session_id,
                    LiveRecognizeStatus::Error,
                    Vec::new(),
                    Some(err),
                );
                return;
            }

            if stop_flag.load(Ordering::Relaxed) {
                self.finish_session(
                    &session_id,
                    LiveRecognizeStatus::Cancelled,
                    latest_matches,
                    None,
                );
                return;
            }

            // 渐进试探点（4s / 8s / 12s）：命中高置信结果立刻早停
            let reached_checkpoint = next_checkpoint_idx < LIVE_PROBE_CHECKPOINTS_SECS.len()
                && elapsed >= LIVE_PROBE_CHECKPOINTS_SECS[next_checkpoint_idx]
                && LIVE_PROBE_CHECKPOINTS_SECS[next_checkpoint_idx] < max_dur;

            let reached_end = elapsed >= max_dur;

            if (reached_checkpoint || reached_end) && pcm_len > (sample_rate as usize) {
                if reached_checkpoint {
                    next_checkpoint_idx += 1;
                }
                let snapshot_pcm = mono_samples.clone();
                self.update_session(&session_id, |snap| {
                    snap.probe_count = snap.probe_count.saturating_add(1);
                });

                match landmark_manager
                    .recognize_mono_pcm(&settings, snapshot_pcm, sample_rate, top_k)
                    .await
                {
                    Ok(resp) => {
                        latest_matches = resp.matches;
                        self.update_session(&session_id, |snap| {
                            snap.matches = latest_matches.clone();
                        });
                        if should_early_stop(&latest_matches) {
                            stop_flag.store(true, Ordering::SeqCst);
                            self.finish_session(
                                &session_id,
                                LiveRecognizeStatus::Matched,
                                latest_matches,
                                None,
                            );
                            return;
                        }
                    }
                    Err(err) => {
                        if reached_end {
                            stop_flag.store(true, Ordering::SeqCst);
                            self.finish_session(
                                &session_id,
                                LiveRecognizeStatus::Error,
                                Vec::new(),
                                Some(err.to_string()),
                            );
                            return;
                        }
                    }
                }
            }

            if reached_end {
                stop_flag.store(true, Ordering::SeqCst);
                let final_status = if has_final_match(&latest_matches) {
                    LiveRecognizeStatus::Matched
                } else {
                    LiveRecognizeStatus::NoMatch
                };
                self.finish_session(&session_id, final_status, latest_matches, None);
                return;
            }
        }
    }

    fn update_session(&self, session_id: &str, f: impl FnOnce(&mut LiveRecognizeSnapshot)) {
        if let Ok(mut guard) = self.state.lock()
            && let Some(snap) = guard.snapshot.as_mut()
            && snap.session_id == session_id
        {
            f(snap);
        }
    }

    fn finish_session(
        &self,
        session_id: &str,
        status: LiveRecognizeStatus,
        matches: Vec<RecognizeMatchItem>,
        error: Option<String>,
    ) {
        if let Ok(mut guard) = self.state.lock()
            && let Some(snap) = guard.snapshot.as_mut()
            && snap.session_id == session_id
        {
            snap.status = status;
            snap.input_level = 0.0;
            snap.matches = matches;
            snap.error = error;
            guard.active_stop = None;
        }
    }
}

fn resolve_selected_device_preview(
    device_id: Option<&str>,
    prefer_loopback: bool,
) -> MeloResult<(String, bool)> {
    let listing = list_capture_devices();
    if listing.devices.is_empty() {
        return Err(MeloError::Message(
            "no_capture_device_available: 当前设备未发现可用麦克风或系统音频环回输入源".to_string(),
        ));
    }
    if let Some(target_id) = device_id.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(found) = listing.devices.iter().find(|d| d.id == target_id) {
            return Ok((found.name.clone(), found.is_loopback));
        }
        return Err(MeloError::Message(format!(
            "capture_device_not_found: {target_id}"
        )));
    }
    if prefer_loopback && let Some(lb) = listing.devices.iter().find(|d| d.is_loopback) {
        return Ok((lb.name.clone(), true));
    }
    let chosen = listing
        .devices
        .iter()
        .find(|d| !d.is_loopback && d.is_default)
        .or_else(|| listing.devices.first())
        .ok_or_else(|| MeloError::Message("no_capture_device_available".to_string()))?;
    Ok((chosen.name.clone(), chosen.is_loopback))
}

fn open_cpal_capture_stream(
    device_id: Option<&str>,
    prefer_loopback: bool,
    shared: Arc<SharedCaptureState>,
) -> MeloResult<(Stream, ReadyCaptureHandle)> {
    let host = cpal::default_host();
    let (device, name, is_loopback, config, sample_format) =
        select_cpal_device(&host, device_id, prefer_loopback)?;

    let channels = usize::from(config.channels.max(1));
    let src_rate = config.sample_rate.max(1);
    // 分配 4 秒单声道无锁环形缓冲，足以覆盖每 200ms 排空周期及短时调度抖动
    let ring_capacity = (src_rate as usize).saturating_mul(4).max(16_384);
    let (producer, consumer) = HeapRb::<f32>::new(ring_capacity).split();

    let err_shared = Arc::clone(&shared);
    let err_fn = move |err: cpal::Error| {
        err_shared.set_error(format!("capture_stream_error: {err}"));
    };

    let stream = match sample_format {
        SampleFormat::F32 => {
            build_input_capture_stream::<f32>(&device, &config, channels, producer, shared, err_fn)?
        }
        SampleFormat::I16 => {
            build_input_capture_stream::<i16>(&device, &config, channels, producer, shared, err_fn)?
        }
        SampleFormat::I32 => {
            build_input_capture_stream::<i32>(&device, &config, channels, producer, shared, err_fn)?
        }
        SampleFormat::U16 => {
            build_input_capture_stream::<u16>(&device, &config, channels, producer, shared, err_fn)?
        }
        other => {
            return Err(MeloError::Message(format!(
                "unsupported_capture_sample_format: {other:?}"
            )));
        }
    };

    Ok((
        stream,
        ReadyCaptureHandle {
            device_name: name,
            is_loopback,
            sample_rate: src_rate,
            consumer,
        },
    ))
}

fn select_cpal_device(
    host: &cpal::Host,
    device_id: Option<&str>,
    prefer_loopback: bool,
) -> MeloResult<(Device, String, bool, StreamConfig, SampleFormat)> {
    let target = device_id.map(str::trim).filter(|s| !s.is_empty());

    // Windows Loopback：直接打开输出设备的 default_output_config 作为输入流
    #[cfg(target_os = "windows")]
    {
        let want_loopback_target = target.and_then(|id| id.strip_prefix("loopback:"));
        if let Some(target_name) = want_loopback_target {
            if let Ok(outputs) = host.output_devices() {
                for dev in outputs {
                    if dev
                        .description()
                        .ok()
                        .map(|d| d.name().to_string())
                        .as_deref()
                        == Some(target_name)
                    {
                        let supported = dev.default_output_config().map_err(|err| {
                            MeloError::Message(format!("loopback_config_failed: {err}"))
                        })?;
                        return Ok((
                            dev,
                            format!("{target_name}（系统声音 Loopback）"),
                            true,
                            supported.config(),
                            supported.sample_format(),
                        ));
                    }
                }
            }
        } else if target.is_none() && prefer_loopback {
            if let Some(dev) = host.default_output_device()
                && let Ok(supported) = dev.default_output_config()
            {
                let name = dev
                    .description()
                    .ok()
                    .map(|d| d.name().to_string())
                    .unwrap_or_else(|| "默认输出".to_string());
                return Ok((
                    dev,
                    format!("{name}（系统声音 Loopback）"),
                    true,
                    supported.config(),
                    supported.sample_format(),
                ));
            }
        }
    }

    let want_input_name = target.and_then(|id| id.strip_prefix("input:")).or(target);
    if let Some(target_name) = want_input_name
        && let Ok(inputs) = host.input_devices()
    {
        for dev in inputs {
            let Ok(desc) = dev.description() else {
                continue;
            };
            if desc.name() == target_name {
                let supported = dev
                    .default_input_config()
                    .map_err(|err| MeloError::Message(format!("input_config_failed: {err}")))?;
                let name = desc.name().to_string();
                let lb = is_monitor_or_virtual_loopback_name(&name);
                return Ok((dev, name, lb, supported.config(), supported.sample_format()));
            }
        }
    }

    if prefer_loopback && let Ok(inputs) = host.input_devices() {
        for dev in inputs {
            let Ok(desc) = dev.description() else {
                continue;
            };
            let name = desc.name().to_string();
            if is_monitor_or_virtual_loopback_name(&name)
                && let Ok(supported) = dev.default_input_config()
            {
                return Ok((
                    dev,
                    name,
                    true,
                    supported.config(),
                    supported.sample_format(),
                ));
            }
        }
    }

    let dev = host
        .default_input_device()
        .ok_or_else(|| MeloError::Message("no_default_input_device".to_string()))?;
    let name = dev
        .description()
        .ok()
        .map(|d| d.name().to_string())
        .unwrap_or_else(|| "默认输入设备".to_string());
    let lb = is_monitor_or_virtual_loopback_name(&name);
    let supported = dev
        .default_input_config()
        .map_err(|err| MeloError::Message(format!("default_input_config_failed: {err}")))?;
    Ok((dev, name, lb, supported.config(), supported.sample_format()))
}

/// 打开 `cpal` 实时音频输入流；回调内严格做到零堆分配、零互斥锁，单声道样本通过无锁 SPSC `ringbuf` 推送。
fn build_input_capture_stream<T>(
    device: &Device,
    config: &StreamConfig,
    channels: usize,
    mut producer: HeapProd<f32>,
    shared: Arc<SharedCaptureState>,
    err_fn: impl FnMut(cpal::Error) + Send + 'static,
) -> MeloResult<Stream>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    device
        .build_input_stream(
            *config,
            move |data: &[T], _: &cpal::InputCallbackInfo| {
                if data.is_empty() {
                    return;
                }
                let frame_count = data.len() / channels;
                if frame_count == 0 {
                    return;
                }
                let inv_channels = 1.0f32 / (channels as f32);
                let mut sum_sq = 0.0f32;
                for f in 0..frame_count {
                    let base = f * channels;
                    let mut s = 0.0f32;
                    for ch in 0..channels {
                        s += <f32 as cpal::FromSample<T>>::from_sample_(data[base + ch]);
                    }
                    s *= inv_channels;
                    sum_sq += s * s;
                    // 环形缓冲偶发满时丢弃样本，绝不阻塞实时音频线程
                    let _ = producer.try_push(s);
                }
                let rms = ((sum_sq / (frame_count as f32)).sqrt() * 3.0).clamp(0.0, 1.0);
                shared.store_rms(rms);
            },
            err_fn,
            None,
        )
        .map_err(|err| MeloError::Message(format!("build_input_stream_failed: {err}")))
}
