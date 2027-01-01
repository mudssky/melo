//! 桌面端进程内嵌纯 Rust 音频播放器与独立队列控制器。
//!
//! 直接复用共享 crate `melo-audio-engine`，提供：
//! - 本地磁盘文件直读 + 远端 HTTP 音频流 `ProgressiveFileSource` 边下边播（免等整首下载即可起播与 Seek）；
//! - 完全脱离 WebView 存活的独立队列推进（`off` / `one` / `list` / `shuffle`）与后台自动切歌（为 T6 WebView 销毁策略铺路）；
//! - ~4Hz 进度节流事件 + 离散状态变更即时推送 `DesktopPlaybackStateEvent`；
//! - 系统托盘、全局媒体键与 OS 媒体控制中心在 Rust 层直连播控。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures_util::StreamExt;
use melo_audio_engine::{
    AudioEngine, AudioEngineConfig, AudioEngineSession, AudioEngineStatus, AudioOutputDeviceInfo,
    AudioStartRequest, AudioStartSource, AudioStreamSpec, DEFAULT_FFT_SIZE, DEFAULT_SPECTRUM_BARS,
    EngineRecvError, EngineRuntimeEvent, EngineStopReason, MIN_PEAK_DB, ProgressiveCancelHandle,
    RealFftSpectrumAnalyzer, create_progressive_file_source,
};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::config::{
    AutoCacheMode, DesktopPrefs, DesktopPrefsState, OfflineCacheFormat, OfflineCacheQuality,
    default_cache_policy,
};
use crate::events::{DesktopMediaAction, DesktopMediaActionEvent};
use crate::media_controls::{MediaMetadataPayload, OsMediaControlsState};
use crate::offline_cache::{
    CacheTrackRequest, OfflineCacheManager, fetch_remote_sidecars_best_effort,
};

/// 进度节流推送间隔（约 4Hz）。
const PROGRESS_TICK_INTERVAL: Duration = Duration::from_millis(250);
/// 频谱帧推送周期（约 50fps，兼顾丝滑视觉与低 IPC 开销）。
const SPECTRUM_FRAME_INTERVAL: Duration = Duration::from_millis(20);
/// 休眠唤醒 / 音频设备热插拔最大自动恢复次数。
pub const MAX_DEVICE_RECOVERY_ATTEMPTS: u32 = 2;
/// 音频设备故障恢复退避间隔（毫秒）：第 1 次 300ms，第 2 次 800ms。
pub const DEVICE_RECOVERY_BACKOFF_MS: [u64; 2] = [300, 800];

/// 休眠唤醒或音频设备热插拔后的恢复计划决策结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceRecoveryPlan {
    /// 使用解析后的目标设备尝试重建音频输出流并从断点续播。
    Reconnect {
        /// 本次重试前应等待的退避时长（毫秒）。
        backoff_ms: u64,
        /// 目标输出设备名称/ID（`None` 表示系统默认设备）。
        target_device: Option<String>,
        /// 原配置设备已不可用，是否已回退至系统默认设备。
        fallback_to_default: bool,
    },
    /// 当前尚未探测到任何可用音频输出设备（可决定是否继续等待下一轮探测）。
    NoDeviceAvailable {
        /// 本次探测对应的退避时长（毫秒）。
        backoff_ms: u64,
        /// 是否仍有剩余重试额度。
        can_retry: bool,
    },
    /// 已达到最大恢复重试次数上限，应干净暂停并向用户上报错误。
    Exhausted,
}

/// 根据当前重试轮次、已配置设备与最新主机音频设备列表，计算声卡故障恢复计划。
///
/// # 参数
/// - `attempt`：当前恢复轮次（从 `0` 开始，`0` 表示首次重试）
/// - `configured_device`：音频引擎当前配置的目标设备名称或 ID（`None` 表示系统默认设备）
/// - `available_devices`：最新枚举到的可用音频输出设备列表
///
/// # 返回值
/// - `DeviceRecoveryPlan`：对应的退避时长与设备回退策略
pub fn resolve_device_recovery_plan(
    attempt: u32,
    configured_device: Option<&str>,
    available_devices: &[AudioOutputDeviceInfo],
) -> DeviceRecoveryPlan {
    let Some(&backoff_ms) = DEVICE_RECOVERY_BACKOFF_MS.get(attempt as usize) else {
        return DeviceRecoveryPlan::Exhausted;
    };
    if attempt >= MAX_DEVICE_RECOVERY_ATTEMPTS {
        return DeviceRecoveryPlan::Exhausted;
    }

    if available_devices.is_empty() {
        return DeviceRecoveryPlan::NoDeviceAvailable {
            backoff_ms,
            can_retry: attempt + 1 < MAX_DEVICE_RECOVERY_ATTEMPTS,
        };
    }

    let normalized_configured = configured_device.map(str::trim).filter(|s| !s.is_empty());

    match normalized_configured {
        Some(target) => {
            let still_present = available_devices
                .iter()
                .any(|dev| dev.id == target || dev.name == target);
            if still_present {
                DeviceRecoveryPlan::Reconnect {
                    backoff_ms,
                    target_device: Some(target.to_string()),
                    fallback_to_default: false,
                }
            } else {
                DeviceRecoveryPlan::Reconnect {
                    backoff_ms,
                    target_device: None,
                    fallback_to_default: true,
                }
            }
        }
        None => DeviceRecoveryPlan::Reconnect {
            backoff_ms,
            target_device: None,
            fallback_to_default: false,
        },
    }
}

/// 桌面端内嵌播放器循环/随机模式。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum NativeRepeatMode {
    /// 顺序播放至列表末尾停止。
    Off,
    /// 单曲循环。
    One,
    /// 列表循环（默认）。
    #[default]
    List,
    /// 随机播放。
    Shuffle,
}

/// 桌面端原生播放队列中的单首曲目描述。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct NativeQueueTrack {
    /// 曲目 ID（来自 Melo 服务端 SQLite）。
    #[specta(type = specta_typescript::Number)]
    pub id: i64,
    /// 曲目标题。
    pub title: String,
    /// 艺人名。
    pub artist: String,
    /// 可选专辑名。
    #[serde(default)]
    pub album: Option<String>,
    /// 估算总时长（秒）。
    #[serde(default)]
    pub duration_seconds: Option<f64>,
    /// 音频流完整 HTTP URL（本机 sidecar 或远端服务端）。
    pub stream_url: String,
    /// 可选 Bearer Token（远端鉴权用）。
    #[serde(default)]
    pub bearer_token: Option<String>,
    /// 可选格式扩展名提示（如 `flac` / `mp3` / `m4a` / `ogg`）。
    #[serde(default)]
    pub ext_hint: Option<String>,
    /// 可选本机磁盘直读路径（文件存在时优先直接打开，跳过 HTTP 下载）。
    #[serde(default)]
    pub local_path: Option<String>,
    /// 可选远端 Profile ID（远端模式播放时传入，用于缓存命中优先与边播边存）。
    #[serde(default)]
    pub profile_id: Option<String>,
    /// 可选稳定音频内容哈希（用于生成稳定缓存键）。
    #[serde(default)]
    pub audio_hash: Option<String>,
    /// 可选封面 HTTP URL（边播边存完整落盘时尽力拉取去重封面）。
    #[serde(default)]
    pub artwork_url: Option<String>,
    /// 可选歌词 HTTP URL（边播边存完整落盘时尽力拉取原样歌词）。
    #[serde(default)]
    pub lyrics_url: Option<String>,
    /// 可选缓存音质档位（缺省沿用 Profile 配置或中性默认值）。
    #[serde(default)]
    pub cache_quality: Option<OfflineCacheQuality>,
    /// 可选缓存封装格式（缺省沿用 Profile 配置或中性默认值）。
    #[serde(default)]
    pub cache_format: Option<OfflineCacheFormat>,
    /// 可选边播边存开关（为 `Some(false)` 时显式跳过自动写入；缺省按 Profile `auto_cache_mode` 决定）。
    #[serde(default)]
    pub auto_cache_on_play: Option<bool>,
}

/// 源音频流技术规格 DTO（与前端 `AudioStreamSpec` 同构）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct NativeStreamSpecDto {
    pub sample_rate: u32,
    pub channels: u16,
    pub bit_depth: Option<u32>,
    pub codec: String,
    pub duration_seconds: Option<f64>,
}

impl From<AudioStreamSpec> for NativeStreamSpecDto {
    fn from(spec: AudioStreamSpec) -> Self {
        Self {
            sample_rate: spec.sample_rate,
            channels: spec.channels,
            bit_depth: spec.bit_depth,
            codec: spec.codec,
            duration_seconds: spec.duration_seconds,
        }
    }
}

/// 原生音频引擎实时状态 DTO（与前端 `AudioEngineStatus` 同构）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct NativeAudioEngineStatusDto {
    pub configured_device: Option<String>,
    pub active_device: Option<String>,
    pub exclusive_mode: bool,
    pub exclusive_active: bool,
    pub source_spec: Option<NativeStreamSpecDto>,
    pub output_sample_rate: Option<u32>,
    pub output_channels: Option<u16>,
    pub resampled: bool,
}

impl From<AudioEngineStatus> for NativeAudioEngineStatusDto {
    fn from(status: AudioEngineStatus) -> Self {
        Self {
            configured_device: status.configured_device,
            active_device: status.active_device,
            exclusive_mode: status.exclusive_mode,
            exclusive_active: status.exclusive_active,
            source_spec: status.source_spec.map(Into::into),
            output_sample_rate: status.output_sample_rate,
            output_channels: status.output_channels,
            resampled: status.resampled,
        }
    }
}

/// 本机可用音频输出设备 DTO（与前端 `AudioOutputDeviceInfo` 同构）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct NativeAudioOutputDeviceDto {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub supported_sample_rates: Vec<u32>,
}

impl From<AudioOutputDeviceInfo> for NativeAudioOutputDeviceDto {
    fn from(info: AudioOutputDeviceInfo) -> Self {
        Self {
            id: info.id,
            name: info.name,
            is_default: info.is_default,
            supported_sample_rates: info.supported_sample_rates,
        }
    }
}

/// 桌面端内嵌原生音频引擎通过 Tauri `Channel` 推送的实时 FFT 频谱与电平帧。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct DesktopSpectrumFrame {
    /// 64 段对数频带归一化能量柱（`0.0..=1.0`，覆盖约 32Hz..=16kHz）。
    pub bars: Vec<f32>,
    /// 左声道 RMS 电平（`0.0..=1.0`）。
    pub rms_left: f32,
    /// 右声道 RMS 电平（`0.0..=1.0`）。
    pub rms_right: f32,
    /// 当前窗口峰值分贝（dBFS，`-96.0..=0.0`）。
    pub peak_db: f32,
    /// 低频段（约 32Hz..=200Hz）综合能量（`0.0..=1.0`）。
    pub bass_energy: f32,
    /// 原生音频引擎当前是否处于播放态。
    pub is_playing: bool,
}

impl DesktopSpectrumFrame {
    /// 构造指定柱数的静音频谱帧（用于暂停/停止瞬间通知前端平滑落底）。
    ///
    /// # 参数
    /// - `bar_count`：频谱柱数量
    ///
    /// # 返回值
    /// - `Self`：全零静音帧
    pub fn silent(bar_count: usize) -> Self {
        Self {
            bars: vec![0.0; bar_count],
            rms_left: 0.0,
            rms_right: 0.0,
            peak_db: MIN_PEAK_DB,
            bass_energy: 0.0,
            is_playing: false,
        }
    }
}

/// 频谱推送线程的可控状态（独立于 `NativePlayerInner` 锁，杜绝锁顺序冲突）。
struct SpectrumControlState {
    generation: u64,
    active: bool,
    state_seq: u64,
}

/// 频谱推送流控制器：无订阅者或暂停时完全阻塞休眠，做到零后台 CPU 消耗。
struct SpectrumStreamController {
    state: Mutex<SpectrumControlState>,
    condvar: Condvar,
}

impl Default for SpectrumStreamController {
    fn default() -> Self {
        Self {
            state: Mutex::new(SpectrumControlState {
                generation: 0,
                active: false,
                state_seq: 0,
            }),
            condvar: Condvar::new(),
        }
    }
}

/// 桌面端内嵌播放器向前端推送的完整状态快照事件（播放中 ~4Hz，状态变更即时推送）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type, Event)]
pub struct DesktopPlaybackStateEvent {
    /// 当前是否处于播放态。
    pub is_playing: bool,
    /// 当前是否正在缓冲/探测音频流头部。
    pub is_loading: bool,
    /// 当前曲目在队列中的索引（`-1` 表示无当前曲目）。
    pub current_index: i32,
    /// 当前曲目 ID（为空表示无曲目）。
    #[specta(type = Option<specta_typescript::Number>)]
    pub current_track_id: Option<i64>,
    /// 队列总长度。
    pub queue_len: u32,
    /// 当前播放进度（秒）。
    pub position_seconds: f64,
    /// 当前曲目总时长（秒）。
    pub duration_seconds: f64,
    /// 音量（`0..=100`）。
    pub volume: u8,
    /// 是否静音。
    pub muted: bool,
    /// 循环/随机模式。
    pub repeat_mode: NativeRepeatMode,
    /// 底层纯 Rust 音频引擎状态快照。
    pub audio_status: NativeAudioEngineStatusDto,
    /// 最近一次错误消息（正常时为 `None`）。
    pub error: Option<String>,
    /// 刚刚自然播完的曲目 ID（仅在自动切歌或列表播完瞬间携带，供前端补报 `naturally_ended` 统计）。
    #[serde(default)]
    #[specta(type = Option<specta_typescript::Number>)]
    pub finished_track_id: Option<i64>,
    /// 当前曲目是否直接命中本地离线缓存池播放（零远端网络流量）。
    #[serde(default)]
    pub playing_from_cache: bool,
}

/// 播放器内部可变状态（全部操作均不跨锁执行阻塞 I/O）。
pub(crate) struct NativePlayerInner {
    pub(crate) queue: Vec<NativeQueueTrack>,
    pub(crate) current_index: Option<usize>,
    pub(crate) repeat_mode: NativeRepeatMode,
    pub(crate) volume: u8,
    pub(crate) muted: bool,
    pub(crate) is_playing: bool,
    pub(crate) is_loading: bool,
    pub(crate) playing_from_cache: bool,
    pub(crate) position_seconds: f64,
    pub(crate) duration_seconds: f64,
    pub(crate) generation: u64,
    pub(crate) active_owner: bool,
    pub(crate) error: Option<String>,
    pub(crate) active_session: Option<Arc<AudioEngineSession>>,
    pub(crate) active_cancel: Option<ProgressiveCancelHandle>,
    pub(crate) active_download: Option<tauri::async_runtime::JoinHandle<()>>,
    pub(crate) last_os_media_bucket: Option<u64>,
    pub(crate) shuffle_seed: u64,
}

impl Default for NativePlayerInner {
    fn default() -> Self {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15)
            | 1;
        Self {
            queue: Vec::new(),
            current_index: None,
            repeat_mode: NativeRepeatMode::List,
            volume: 82,
            muted: false,
            is_playing: false,
            is_loading: false,
            playing_from_cache: false,
            position_seconds: 0.0,
            duration_seconds: 0.0,
            generation: 0,
            active_owner: false,
            error: None,
            active_session: None,
            active_cancel: None,
            active_download: None,
            last_os_media_bucket: None,
            shuffle_seed: seed,
        }
    }
}

impl NativePlayerInner {
    /// 计算生效的线性软件音量系数（`0.0..=1.0`）。
    pub(crate) fn effective_volume_factor(volume: u8, muted: bool) -> f32 {
        if muted {
            0.0
        } else {
            f32::from(volume.min(100)) / 100.0
        }
    }

    /// Xorshift64 轻量伪随机数生成（避免引入额外随机数依赖）。
    fn next_random_u64(&mut self) -> u64 {
        let mut x = self.shuffle_seed;
        if x == 0 {
            x = 0x9E37_79B9_7F4A_7C15;
        }
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.shuffle_seed = x;
        x
    }

    /// 计算「自动播完（NaturalEof）」时的下一首目标索引；返回 `None` 表示到达列表末尾应停止。
    pub(crate) fn next_index_on_eof(&mut self) -> Option<usize> {
        let len = self.queue.len();
        if len == 0 {
            return None;
        }
        let cur = self.current_index.unwrap_or(0).min(len - 1);
        match self.repeat_mode {
            NativeRepeatMode::One => Some(cur),
            NativeRepeatMode::Off => {
                if cur + 1 < len {
                    Some(cur + 1)
                } else {
                    None
                }
            }
            NativeRepeatMode::List => Some((cur + 1) % len),
            NativeRepeatMode::Shuffle => {
                if len == 1 {
                    Some(0)
                } else {
                    let candidate = (self.next_random_u64() as usize) % len;
                    if candidate == cur {
                        Some((cur + 1) % len)
                    } else {
                        Some(candidate)
                    }
                }
            }
        }
    }

    /// 计算「手动点击下一首」的目标索引（单曲循环下手动下一首也正常切下一首）。
    pub(crate) fn next_index_manual(&mut self) -> Option<usize> {
        let len = self.queue.len();
        if len == 0 {
            return None;
        }
        let cur = self.current_index.unwrap_or(0).min(len - 1);
        match self.repeat_mode {
            NativeRepeatMode::Off => {
                if cur + 1 < len {
                    Some(cur + 1)
                } else {
                    None
                }
            }
            NativeRepeatMode::One | NativeRepeatMode::List => Some((cur + 1) % len),
            NativeRepeatMode::Shuffle => {
                if len == 1 {
                    Some(0)
                } else {
                    let candidate = (self.next_random_u64() as usize) % len;
                    if candidate == cur {
                        Some((cur + 1) % len)
                    } else {
                        Some(candidate)
                    }
                }
            }
        }
    }

    /// 计算「手动点击上一首」的目标索引。
    pub(crate) fn prev_index_manual(&self) -> Option<usize> {
        let len = self.queue.len();
        if len == 0 {
            return None;
        }
        let cur = self.current_index.unwrap_or(0).min(len - 1);
        match self.repeat_mode {
            NativeRepeatMode::Off => Some(cur.saturating_sub(1)),
            NativeRepeatMode::One | NativeRepeatMode::List | NativeRepeatMode::Shuffle => {
                Some((cur + len - 1) % len)
            }
        }
    }

    /// 导出状态事件快照。
    pub(crate) fn snapshot(
        &self,
        audio_status: AudioEngineStatus,
        finished_track_id: Option<i64>,
    ) -> DesktopPlaybackStateEvent {
        let current_track = self.current_index.and_then(|idx| self.queue.get(idx));
        let duration = if self.duration_seconds > 0.0 {
            self.duration_seconds
        } else {
            current_track
                .and_then(|t| t.duration_seconds)
                .unwrap_or(0.0)
        };
        DesktopPlaybackStateEvent {
            is_playing: self.is_playing,
            is_loading: self.is_loading,
            current_index: self
                .current_index
                .and_then(|idx| i32::try_from(idx).ok())
                .unwrap_or(-1),
            current_track_id: current_track.map(|t| t.id),
            queue_len: u32::try_from(self.queue.len()).unwrap_or(u32::MAX),
            position_seconds: self.position_seconds.max(0.0),
            duration_seconds: duration.max(0.0),
            volume: self.volume.min(100),
            muted: self.muted,
            repeat_mode: self.repeat_mode,
            audio_status: audio_status.into(),
            error: self.error.clone(),
            finished_track_id,
            playing_from_cache: self.playing_from_cache,
        }
    }

    /// 取消当前进行中的流式源、下载任务与活跃播放会话。
    fn abort_active_handles(&mut self) {
        if let Some(cancel) = self.active_cancel.take() {
            cancel.cancel();
        }
        if let Some(dl) = self.active_download.take() {
            dl.abort();
        }
        if let Some(session) = self.active_session.take() {
            let _ = session.stop();
        }
    }
}

/// 托管在 Tauri State 中的桌面端内嵌纯 Rust 播放器（可独立于 WebView 存活）。
#[derive(Clone)]
pub struct NativePlayerState {
    engine: Arc<AudioEngine>,
    inner: Arc<Mutex<NativePlayerInner>>,
    app_handle: Arc<Mutex<Option<AppHandle>>>,
    offline_cache: Arc<Mutex<Option<OfflineCacheManager>>>,
    http_client: reqwest::Client,
    monitor_started: Arc<AtomicBool>,
    shutdown_flag: Arc<AtomicBool>,
    spectrum: Arc<SpectrumStreamController>,
}

impl Default for NativePlayerState {
    fn default() -> Self {
        Self::new()
    }
}

impl NativePlayerState {
    /// 创建桌面端内嵌播放器状态容器（默认不打开声卡，零启动延迟）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Self`：就绪的播放器状态容器
    pub fn new() -> Self {
        let http_client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            engine: Arc::new(AudioEngine::new(AudioEngineConfig::default())),
            inner: Arc::new(Mutex::new(NativePlayerInner::default())),
            app_handle: Arc::new(Mutex::new(None)),
            offline_cache: Arc::new(Mutex::new(None)),
            http_client,
            monitor_started: Arc::new(AtomicBool::new(false)),
            shutdown_flag: Arc::new(AtomicBool::new(false)),
            spectrum: Arc::new(SpectrumStreamController::default()),
        }
    }

    /// 绑定离线缓存管理器（`lib.rs` 启动期与单元测试可直接注入同一管理器实例）。
    pub fn attach_offline_cache(&self, cache: OfflineCacheManager) {
        *self
            .offline_cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(cache);
    }

    fn resolve_offline_cache(&self) -> Option<OfflineCacheManager> {
        if let Some(cache) = self
            .offline_cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
        {
            return Some(cache);
        }
        let app = self
            .app_handle
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()?;
        app.try_state::<OfflineCacheManager>()
            .map(|s| s.inner().clone())
    }

    fn resolve_prefs_snapshot(&self) -> DesktopPrefs {
        let app = self
            .app_handle
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        app.and_then(|handle| {
            handle
                .try_state::<DesktopPrefsState>()
                .map(|s| s.snapshot())
        })
        .unwrap_or_default()
    }

    /// 绑定 Tauri `AppHandle` 并启动后台 ~4Hz 进度广播监视线程。
    ///
    /// # 参数
    /// - `app`：Tauri 应用句柄
    ///
    /// # 返回值
    /// - 无
    pub fn attach_app(&self, app: AppHandle) {
        *self
            .app_handle
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(app);

        if self
            .monitor_started
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            let player = self.clone();
            let _ = std::thread::Builder::new()
                .name("melo-native-player-tick".to_string())
                .spawn(move || {
                    while !player.shutdown_flag.load(Ordering::Acquire) {
                        std::thread::sleep(PROGRESS_TICK_INTERVAL);
                        player.tick_progress();
                    }
                });
        }
    }

    /// 退出应用时停止所有播放线程、频谱推送与后台下载任务。
    pub fn shutdown(&self) {
        self.shutdown_flag.store(true, Ordering::Release);
        self.set_spectrum_active(false);
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        inner.generation = inner.generation.saturating_add(1);
        inner.is_playing = false;
        inner.is_loading = false;
        inner.abort_active_handles();
        self.engine.stop_active();
    }

    /// 订阅桌面端原生音频引擎的实时 FFT 频谱流（经 Tauri `Channel` 按 ~50fps 推送）。
    ///
    /// 设计约束：
    /// - 重复订阅自动替换并立即终止旧推送线程；
    /// - 播放器暂停/停止时自动关闭 PCM 抽头并在 `Condvar` 上完全休眠（零 CPU）；
    /// - 前端隐藏/卸载或 `Channel` 关闭后自动退出推送线程并关闭抽头。
    ///
    /// # 参数
    /// - `channel`：前端传入的 Tauri `Channel<DesktopSpectrumFrame>`
    ///
    /// # 返回值
    /// - `Result<(), String>`：订阅启动成功返回 `Ok(())`
    pub fn subscribe_spectrum(
        &self,
        channel: tauri::ipc::Channel<DesktopSpectrumFrame>,
    ) -> Result<(), String> {
        if self.shutdown_flag.load(Ordering::Acquire) {
            return Ok(());
        }
        let my_gen = {
            let mut ctrl = self
                .spectrum
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            ctrl.generation = ctrl.generation.saturating_add(1);
            ctrl.active = true;
            ctrl.state_seq = ctrl.state_seq.saturating_add(1);
            let gen_id = ctrl.generation;
            self.spectrum.condvar.notify_all();
            gen_id
        };

        let player = self.clone();
        std::thread::Builder::new()
            .name(format!("melo-native-spectrum-{my_gen}"))
            .spawn(move || {
                player.run_spectrum_loop(my_gen, channel);
            })
            .map_err(|err| format!("spawn native spectrum thread failed: {err}"))?;

        Ok(())
    }

    /// 显式切换实时 FFT 频谱流激活状态（传 `false` 立即取消订阅、退出推送线程并关闭 PCM 抽头）。
    ///
    /// # 参数
    /// - `active`：`false` 立即停止所有频谱计算与推送；`true` 唤醒已有订阅者重新检查播放状态
    pub fn set_spectrum_active(&self, active: bool) {
        let mut ctrl = self
            .spectrum
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !active {
            ctrl.generation = ctrl.generation.saturating_add(1);
            ctrl.active = false;
            self.engine.meter().set_spectrum_tap_active(false);
        }
        ctrl.state_seq = ctrl.state_seq.saturating_add(1);
        self.spectrum.condvar.notify_all();
    }

    /// 查询当前是否存在活跃的频谱流订阅者（供单测与诊断校验）。
    pub fn is_spectrum_active(&self) -> bool {
        self.spectrum
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .active
    }

    /// 通知频谱推送线程播放状态已变化（播放/暂停/停止/加载完成时即时唤醒，避免轮询）。
    fn notify_spectrum_playback_changed(&self) {
        let mut ctrl = self
            .spectrum
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        ctrl.state_seq = ctrl.state_seq.saturating_add(1);
        self.spectrum.condvar.notify_all();
    }

    /// 判断原生引擎当前是否处于可产出实时 PCM 的活跃播放态。
    fn is_playing_active(&self) -> bool {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        inner.is_playing && !inner.is_loading && inner.active_session.is_some()
    }

    /// 频谱推送线程主循环：仅在「存在活跃订阅 + 正在播放」时执行 FFT，其余时间零 CPU 休眠。
    fn run_spectrum_loop(&self, my_gen: u64, channel: tauri::ipc::Channel<DesktopSpectrumFrame>) {
        let meter = self.engine.meter();
        let mut analyzer = RealFftSpectrumAnalyzer::new(DEFAULT_FFT_SIZE, DEFAULT_SPECTRUM_BARS);
        let mut scratch_pcm = Vec::with_capacity(4096);
        let mut tap_enabled = false;
        let mut sent_idle_frame = false;

        loop {
            let (keep_running, observed_seq) = {
                let ctrl = self
                    .spectrum
                    .state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                let keep = !self.shutdown_flag.load(Ordering::Acquire)
                    && ctrl.active
                    && ctrl.generation == my_gen;
                (keep, ctrl.state_seq)
            };
            if !keep_running {
                break;
            }

            if self.is_playing_active() {
                if !tap_enabled {
                    meter.set_spectrum_tap_active(true);
                    tap_enabled = true;
                }
                sent_idle_frame = false;

                let frame = analyzer.analyze_from_meter(&meter, &mut scratch_pcm);
                let payload = DesktopSpectrumFrame {
                    bars: frame.bars,
                    rms_left: frame.rms_left,
                    rms_right: frame.rms_right,
                    peak_db: frame.peak_db,
                    bass_energy: frame.bass_energy,
                    is_playing: true,
                };
                if channel.send(payload).is_err() {
                    break;
                }

                let ctrl = self
                    .spectrum
                    .state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                if !self.shutdown_flag.load(Ordering::Acquire)
                    && ctrl.active
                    && ctrl.generation == my_gen
                    && ctrl.state_seq == observed_seq
                {
                    let _ = self
                        .spectrum
                        .condvar
                        .wait_timeout(ctrl, SPECTRUM_FRAME_INTERVAL);
                }
            } else {
                if tap_enabled {
                    meter.set_spectrum_tap_active(false);
                    tap_enabled = false;
                }
                analyzer.reset();
                if !sent_idle_frame {
                    if channel
                        .send(DesktopSpectrumFrame::silent(DEFAULT_SPECTRUM_BARS))
                        .is_err()
                    {
                        break;
                    }
                    sent_idle_frame = true;
                }

                // 暂停/停止期间完全阻塞在 Condvar 上，不跑定时器也不跑 FFT（真 0% CPU）。
                let mut ctrl = self
                    .spectrum
                    .state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                while !self.shutdown_flag.load(Ordering::Acquire)
                    && ctrl.active
                    && ctrl.generation == my_gen
                    && ctrl.state_seq == observed_seq
                {
                    ctrl = self
                        .spectrum
                        .condvar
                        .wait(ctrl)
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                }
            }
        }

        let mut ctrl = self
            .spectrum
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if ctrl.generation == my_gen {
            ctrl.active = false;
            meter.set_spectrum_tap_active(false);
        }
    }

    /// 当前是否由原生播放器接管桌面端播控与媒体键归属权。
    pub fn is_active_owner(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .active_owner
    }

    /// 替换队列并从 `start_index` 立即起播（支持可选断点续播秒数与初始音量/静音/循环模式）。
    pub fn play_queue(
        &self,
        tracks: Vec<NativeQueueTrack>,
        start_index: u32,
        initial_position_seconds: Option<f64>,
        repeat_mode: Option<NativeRepeatMode>,
        volume: Option<u8>,
        muted: Option<bool>,
    ) -> Result<DesktopPlaybackStateEvent, String> {
        if tracks.is_empty() {
            return self.stop(false);
        }
        let clamped_idx = (start_index as usize).min(tracks.len() - 1);
        {
            let mut inner = self
                .inner
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            inner.queue = tracks;
            inner.current_index = Some(clamped_idx);
            inner.active_owner = true;
            if let Some(mode) = repeat_mode {
                inner.repeat_mode = mode;
            }
            if let Some(vol) = volume {
                inner.volume = vol.min(100);
            }
            if let Some(is_muted) = muted {
                inner.muted = is_muted;
            }
        }
        Ok(self.start_current_track(initial_position_seconds, None))
    }

    /// 在不中断当前曲目播放的前提下更新队列（如插播下一首、删除队列项或元数据补全）。
    pub fn update_queue(
        &self,
        tracks: Vec<NativeQueueTrack>,
        current_index: i32,
    ) -> Result<DesktopPlaybackStateEvent, String> {
        let (snapshot, queue_empty) = {
            let mut inner = self
                .inner
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            inner.queue = tracks;
            if inner.queue.is_empty() {
                inner.current_index = None;
                inner.is_playing = false;
                inner.is_loading = false;
                inner.position_seconds = 0.0;
                inner.duration_seconds = 0.0;
                inner.last_os_media_bucket = None;
                inner.abort_active_handles();
                self.engine.stop_active();
            } else if current_index >= 0 && (current_index as usize) < inner.queue.len() {
                inner.current_index = Some(current_index as usize);
                inner.active_owner = true;
            } else {
                inner.current_index = Some(0);
                inner.active_owner = true;
            }
            (
                inner.snapshot(self.engine.status(), None),
                inner.queue.is_empty(),
            )
        };
        self.emit_state(&snapshot);
        self.sync_os_media_controls(&snapshot, queue_empty);
        self.notify_spectrum_playback_changed();
        Ok(snapshot)
    }

    /// 切换播放/暂停状态。
    pub fn toggle_play(&self) -> Result<DesktopPlaybackStateEvent, String> {
        let should_pause = {
            let inner = self
                .inner
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            inner.is_playing
        };
        if should_pause {
            self.pause()
        } else {
            self.play()
        }
    }

    /// 恢复播放；若当前无活跃会话但队列中有曲目，则从断点位置重新起播。
    pub fn play(&self) -> Result<DesktopPlaybackStateEvent, String> {
        let action = {
            let mut inner = self
                .inner
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if inner.queue.is_empty() {
                return Ok(inner.snapshot(self.engine.status(), None));
            }
            if inner.current_index.is_none() {
                inner.current_index = Some(0);
            }
            inner.active_owner = true;
            if let Some(session) = inner.active_session.as_ref() {
                session.resume().map_err(|err| err.to_string())?;
                inner.is_playing = true;
                inner.error = None;
                None
            } else if inner.is_loading {
                inner.is_playing = true;
                None
            } else {
                Some(inner.position_seconds)
            }
        };

        if let Some(resume_pos) = action {
            let pos = if resume_pos > 0.5 {
                Some(resume_pos)
            } else {
                None
            };
            return Ok(self.start_current_track(pos, None));
        }

        let snap = self.status();
        self.emit_state(&snap);
        self.sync_os_media_controls(&snap, false);
        self.notify_spectrum_playback_changed();
        Ok(snap)
    }

    /// 暂停播放并保留当前进度断点。
    pub fn pause(&self) -> Result<DesktopPlaybackStateEvent, String> {
        let snap = {
            let mut inner = self
                .inner
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(session) = inner.active_session.clone() {
                if let Some(pos) = session.current_position() {
                    inner.position_seconds = pos.as_secs_f64();
                }
                session.pause().map_err(|err| err.to_string())?;
            }
            inner.is_playing = false;
            inner.snapshot(self.engine.status(), None)
        };
        self.emit_state(&snap);
        self.sync_os_media_controls(&snap, false);
        self.notify_spectrum_playback_changed();
        Ok(snap)
    }

    /// 停止播放并释放声卡；`release_owner` 为 `true` 时交还媒体键归属权（切往非常规通道时调用）。
    pub fn stop(&self, release_owner: bool) -> Result<DesktopPlaybackStateEvent, String> {
        let snap = {
            let mut inner = self
                .inner
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            inner.generation = inner.generation.saturating_add(1);
            inner.is_playing = false;
            inner.is_loading = false;
            inner.playing_from_cache = false;
            inner.position_seconds = 0.0;
            inner.last_os_media_bucket = None;
            inner.error = None;
            if release_owner {
                inner.active_owner = false;
            }
            inner.abort_active_handles();
            self.engine.stop_active();
            inner.snapshot(self.engine.status(), None)
        };
        self.emit_state(&snap);
        self.sync_os_media_controls(&snap, true);
        self.notify_spectrum_playback_changed();
        Ok(snap)
    }

    /// 手动切至下一首。
    pub fn next(&self) -> Result<DesktopPlaybackStateEvent, String> {
        let target = {
            let mut inner = self
                .inner
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let next_idx = inner.next_index_manual();
            if let Some(idx) = next_idx {
                inner.current_index = Some(idx);
                inner.active_owner = true;
            }
            next_idx
        };
        if target.is_some() {
            Ok(self.start_current_track(None, None))
        } else {
            self.stop(false)
        }
    }

    /// 手动切至上一首（当前曲目已播超 4 秒时优先回到本曲开头，与前端交互一致）。
    pub fn previous(&self) -> Result<DesktopPlaybackStateEvent, String> {
        let should_restart_current = {
            let mut inner = self
                .inner
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(session) = inner.active_session.as_ref()
                && let Some(pos) = session.current_position()
            {
                inner.position_seconds = pos.as_secs_f64();
            }
            inner.position_seconds > 4.0 && inner.active_session.is_some()
        };
        if should_restart_current {
            return self.seek(0.0);
        }

        let target = {
            let mut inner = self
                .inner
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let prev_idx = inner.prev_index_manual();
            if let Some(idx) = prev_idx {
                inner.current_index = Some(idx);
                inner.active_owner = true;
            }
            prev_idx
        };
        if target.is_some() {
            Ok(self.start_current_track(None, None))
        } else {
            self.stop(false)
        }
    }

    /// 跳转到目标秒数（活跃会话执行解码器精准 Seek，未加载会话仅更新断点位置）。
    pub fn seek(&self, position_seconds: f64) -> Result<DesktopPlaybackStateEvent, String> {
        let clamped = if position_seconds.is_finite() {
            position_seconds.max(0.0)
        } else {
            0.0
        };
        let active_session = {
            let mut inner = self
                .inner
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            inner.position_seconds = clamped;
            inner.active_session.clone()
        };

        if let Some(session) = active_session {
            let actual = session
                .seek_confirmed(Duration::from_secs_f64(clamped))
                .map_err(|err| err.to_string())?;
            let mut inner = self
                .inner
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            inner.position_seconds = actual.as_secs_f64();
        }

        let snap = self.status();
        self.emit_state(&snap);
        self.sync_os_media_controls(&snap, false);
        Ok(snap)
    }

    /// 设置音量（自动夹紧至 `0..=100`）。
    pub fn set_volume(&self, volume: u8) -> Result<DesktopPlaybackStateEvent, String> {
        let clamped = volume.min(100);
        let snap = {
            let mut inner = self
                .inner
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            inner.volume = clamped;
            let factor = NativePlayerInner::effective_volume_factor(inner.volume, inner.muted);
            if let Some(session) = inner.active_session.as_ref() {
                let _ = session.set_volume(factor);
            }
            inner.snapshot(self.engine.status(), None)
        };
        self.emit_state(&snap);
        Ok(snap)
    }

    /// 切换静音状态。
    pub fn set_mute(&self, muted: bool) -> Result<DesktopPlaybackStateEvent, String> {
        let snap = {
            let mut inner = self
                .inner
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            inner.muted = muted;
            let factor = NativePlayerInner::effective_volume_factor(inner.volume, inner.muted);
            if let Some(session) = inner.active_session.as_ref() {
                let _ = session.set_volume(factor);
            }
            inner.snapshot(self.engine.status(), None)
        };
        self.emit_state(&snap);
        Ok(snap)
    }

    /// 设置队列循环/随机模式。
    pub fn set_repeat(
        &self,
        repeat_mode: NativeRepeatMode,
    ) -> Result<DesktopPlaybackStateEvent, String> {
        let snap = {
            let mut inner = self
                .inner
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            inner.repeat_mode = repeat_mode;
            inner.snapshot(self.engine.status(), None)
        };
        self.emit_state(&snap);
        Ok(snap)
    }

    /// 切换本机目标音频输出设备（若当前正在播放，自动在当前位置无缝重开输出流）。
    pub fn set_device(&self, device: Option<String>) -> Result<DesktopPlaybackStateEvent, String> {
        self.engine.set_output_device(device);
        let resume_pos = {
            let mut inner = self
                .inner
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if inner.is_playing && inner.current_index.is_some() {
                if let Some(session) = inner.active_session.as_ref()
                    && let Some(pos) = session.current_position()
                {
                    inner.position_seconds = pos.as_secs_f64();
                }
                Some(inner.position_seconds)
            } else {
                None
            }
        };
        if let Some(pos) = resume_pos {
            return Ok(self.start_current_track(Some(pos), None));
        }
        let snap = self.status();
        self.emit_state(&snap);
        Ok(snap)
    }

    /// 切换独占 / Bit-Perfect 偏好（下一次切歌或重启流生效）。
    pub fn set_exclusive(&self, enabled: bool) -> Result<DesktopPlaybackStateEvent, String> {
        self.engine.set_exclusive_mode(enabled);
        let snap = self.status();
        self.emit_state(&snap);
        Ok(snap)
    }

    /// 读取当前完整播放状态快照。
    pub fn status(&self) -> DesktopPlaybackStateEvent {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if inner.is_playing
            && !inner.is_loading
            && let Some(session) = inner.active_session.as_ref()
            && let Some(pos) = session.current_position()
        {
            inner.position_seconds = pos.as_secs_f64();
        }
        inner.snapshot(self.engine.status(), None)
    }

    /// 枚举当前主机所有可用音频输出设备。
    pub fn list_devices(&self) -> Vec<NativeAudioOutputDeviceDto> {
        self.engine
            .list_devices()
            .into_iter()
            .map(Into::into)
            .collect()
    }

    /// 在原生播放器拥有归属权时直接处理来自托盘/全局媒体键/OS 媒体中心的播控动作。
    ///
    /// # 返回值
    /// - `true`：已由原生播放器在 Rust 层消费，无需再派发给 WebView 重复执行
    /// - `false`：当前非原生归属态，调用方应转发给 WebView
    pub fn handle_media_action(&self, action: DesktopMediaAction) -> bool {
        if !self.is_active_owner() {
            return false;
        }
        let result = match action {
            DesktopMediaAction::PlayPause => self.toggle_play(),
            DesktopMediaAction::Play => self.play(),
            DesktopMediaAction::Pause => self.pause(),
            DesktopMediaAction::Next => self.next(),
            DesktopMediaAction::Previous => self.previous(),
            DesktopMediaAction::Stop => self.stop(false),
        };
        if let Err(err) = result {
            log::warn!("native player failed to handle media action {action:?}: {err}");
        }
        true
    }

    /// 核心装载与起播流程：不跨锁阻塞，支持本地直读与远端 HTTP `ProgressiveFileSource` 边下边播。
    fn start_current_track(
        &self,
        initial_position: Option<f64>,
        finished_track_id: Option<i64>,
    ) -> DesktopPlaybackStateEvent {
        let (gen_id, track, volume_factor, immediate_snap) = {
            let mut inner = self
                .inner
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            inner.abort_active_handles();
            self.engine.stop_active();

            let Some(idx) = inner.current_index else {
                inner.is_playing = false;
                inner.is_loading = false;
                let snap = inner.snapshot(self.engine.status(), finished_track_id);
                return snap;
            };
            let Some(track) = inner.queue.get(idx).cloned() else {
                inner.current_index = None;
                inner.is_playing = false;
                inner.is_loading = false;
                let snap = inner.snapshot(self.engine.status(), finished_track_id);
                return snap;
            };

            inner.generation = inner.generation.saturating_add(1);
            let gen_id = inner.generation;
            let start_pos = initial_position
                .filter(|v| v.is_finite() && *v > 0.0)
                .unwrap_or(0.0);
            inner.is_playing = true;
            inner.is_loading = true;
            inner.playing_from_cache = false;
            inner.position_seconds = start_pos;
            inner.last_os_media_bucket = Some((start_pos.max(0.0) as u64) / 5);
            inner.duration_seconds = track.duration_seconds.unwrap_or(0.0);
            inner.error = None;
            let volume_factor =
                NativePlayerInner::effective_volume_factor(inner.volume, inner.muted);
            let snap = inner.snapshot(self.engine.status(), finished_track_id);
            (gen_id, track, volume_factor, snap)
        };

        self.emit_state(&immediate_snap);
        self.sync_os_media_controls(&immediate_snap, false);

        let player = self.clone();
        tauri::async_runtime::spawn(async move {
            player
                .load_and_run_track(gen_id, track, volume_factor, initial_position)
                .await;
        });

        immediate_snap
    }

    /// 异步装载当前曲目并附着活跃播放会话。
    async fn load_and_run_track(
        self,
        gen_id: u64,
        track: NativeQueueTrack,
        volume_factor: f32,
        initial_position: Option<f64>,
    ) {
        match self
            .prepare_and_open_session(gen_id, track, volume_factor, initial_position)
            .await
        {
            Ok(Some(session)) => self.attach_opened_session(gen_id, session),
            Ok(None) => {}
            Err(err) => self.record_load_error(gen_id, err),
        }
    }

    /// 异步解析本地文件、离线缓存池命中或建立 HTTP Progressive 边播边存流，并在阻塞池启动 `AudioEngine` 解码会话。
    async fn prepare_and_open_session(
        &self,
        gen_id: u64,
        track: NativeQueueTrack,
        volume_factor: f32,
        initial_position: Option<f64>,
    ) -> Result<Option<Arc<AudioEngineSession>>, String> {
        let local_file = track
            .local_path
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
            .filter(|p| p.is_file());

        let offline_cache = self.resolve_offline_cache();
        let profile_id = track
            .profile_id
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(str::to_string);

        // 1. 优先本地直读路径；其次远端模式下优先命中本地离线缓存池（刷新 LRU，零远端网络流量）
        let cached_hit = if local_file.is_none()
            && let (Some(cache), Some(pid)) = (offline_cache.as_ref(), profile_id.as_deref())
        {
            cache.find_cached_audio_with_path(pid, track.id, track.cache_quality)
        } else {
            None
        };

        let start_source = if let Some(path) = local_file {
            AudioStartSource::FilePath(path)
        } else if let Some((_entry, cached_path)) = cached_hit {
            {
                let mut inner = self
                    .inner
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                if inner.generation != gen_id {
                    return Ok(None);
                }
                inner.playing_from_cache = true;
            }
            AudioStartSource::FilePath(cached_path)
        } else {
            // 2. 缓存未命中：发起 HTTP 流式拉取（携带可选 Bearer Token）并立即交由 ProgressiveFileSource 边下边播
            let mut req = self.http_client.get(&track.stream_url);
            if let Some(token) = track
                .bearer_token
                .as_deref()
                .map(str::trim)
                .filter(|t| !t.is_empty())
            {
                req = req.bearer_auth(token);
            }
            let response = req
                .send()
                .await
                .map_err(|err| format!("stream_request_failed: {err}"))?;
            if !response.status().is_success() {
                return Err(format!("stream_http_status:{}", response.status().as_u16()));
            }
            let total_len = response.content_length();
            let content_type_hint = response
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .and_then(infer_ext_from_content_type);
            let ext_hint = track
                .ext_hint
                .as_deref()
                .map(str::trim)
                .filter(|e| !e.is_empty())
                .map(ToString::to_string)
                .or_else(|| content_type_hint.map(ToString::to_string))
                .or_else(|| infer_ext_from_url(&track.stream_url));

            let (progressive_source, mut writer) = create_progressive_file_source(total_len)
                .map_err(|err| format!("progressive_temp_file_failed: {err}"))?;
            let cancel_handle = progressive_source.cancel_handle();

            // 3. 远端模式且 auto_cache_mode == Auto 时准备边播边存暂存分片（仅完整 EOF 才原子提交）
            let prefs_snapshot = self.resolve_prefs_snapshot();
            let stream_cache_plan = offline_cache.as_ref().and_then(|cache| {
                resolve_stream_cache_plan(&track, &prefs_snapshot).map(|plan| (cache.clone(), plan))
            });
            let mut staged_cache =
                stream_cache_plan.as_ref().and_then(|(cache, plan)| {
                    match cache.begin_staged_audio(&plan.profile_id) {
                        Ok(staged) => Some(staged),
                        Err(err) => {
                            log::warn!("failed to create staged cache file: {err}");
                            None
                        }
                    }
                });

            let http_client_for_sidecars = self.http_client.clone();
            let track_for_cache = track.clone();
            let audio_ext_for_cache = content_type_hint
                .map(ToString::to_string)
                .or_else(|| ext_hint.clone())
                .unwrap_or_else(|| "mp3".to_string());

            // 确认代次未过期后再登记取消句柄与后台下载任务
            let download_handle = tauri::async_runtime::spawn(async move {
                let mut stream = response.bytes_stream();
                while let Some(chunk_res) = stream.next().await {
                    if writer.is_cancelled() {
                        return;
                    }
                    match chunk_res {
                        Ok(bytes) => {
                            if writer.write_chunk(&bytes).is_err() {
                                return;
                            }
                            if let Some(staged) = staged_cache.as_mut()
                                && let Err(err) = staged.write_chunk(&bytes)
                            {
                                log::warn!(
                                    "staged stream cache write failed (disabling for track): {err}"
                                );
                                staged_cache = None;
                            }
                        }
                        Err(err) => {
                            writer.fail(format!("stream_read_failed: {err}"));
                            return;
                        }
                    }
                }
                let cancelled = writer.is_cancelled();
                writer.finish();

                // 仅在流完整到达 EOF、未被取消且字节数与 Content-Length 匹配时原子提交 Auto LRU 缓存
                if !cancelled
                    && let (Some((cache, plan)), Some(staged)) = (stream_cache_plan, staged_cache)
                {
                    let written = staged.bytes_written();
                    let complete =
                        written > 0 && total_len.is_none_or(|expected| written == expected);
                    if complete {
                        let (artwork_owned, lyrics_owned) = fetch_remote_sidecars_best_effort(
                            &http_client_for_sidecars,
                            track_for_cache.artwork_url.as_deref(),
                            track_for_cache.lyrics_url.as_deref(),
                            track_for_cache.bearer_token.as_deref(),
                        )
                        .await;
                        let cache_req = CacheTrackRequest {
                            profile_id: plan.profile_id.clone(),
                            song_id: track_for_cache.id,
                            audio_hash: track_for_cache.audio_hash.clone(),
                            title: track_for_cache.title.clone(),
                            artist: track_for_cache.artist.clone(),
                            album: track_for_cache.album.clone(),
                            duration_seconds: track_for_cache.duration_seconds,
                            source_format: Some(audio_ext_for_cache.clone()),
                            pinned: false,
                        };
                        if let Err(err) = cache.commit_staged_audio(
                            &plan.profile_id,
                            plan.max_auto_cache_bytes,
                            &cache_req,
                            plan.quality,
                            plan.format,
                            &audio_ext_for_cache,
                            staged,
                            artwork_owned
                                .as_ref()
                                .map(|(ext, bytes)| (ext.as_str(), bytes.as_slice())),
                            lyrics_owned
                                .as_ref()
                                .map(|(ext, text)| (ext.as_str(), text.as_str())),
                        ) {
                            log::warn!("commit stream-while-caching entry failed: {err}");
                        }
                    }
                }
            });

            {
                let mut inner = self
                    .inner
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                if inner.generation != gen_id {
                    cancel_handle.cancel();
                    download_handle.abort();
                    return Ok(None);
                }
                inner.active_cancel = Some(cancel_handle);
                inner.active_download = Some(download_handle);
            }

            AudioStartSource::MediaSource {
                source: Box::new(progressive_source),
                label: PathBuf::from(&track.stream_url),
                ext_hint,
            }
        };

        let engine = Arc::clone(&self.engine);
        let open_result = tauri::async_runtime::spawn_blocking(move || {
            let session = engine.start_session(AudioStartRequest {
                source: start_source,
                generation: gen_id,
                volume_factor,
            })?;
            if let Some(pos) = initial_position
                && pos.is_finite()
                && pos > 0.5
            {
                let _ = session.seek_confirmed(Duration::from_secs_f64(pos));
            }
            Ok::<AudioEngineSession, melo_audio_engine::AudioEngineError>(session)
        })
        .await;

        let session = match open_result {
            Ok(Ok(session)) => Arc::new(session),
            Ok(Err(err)) => return Err(err.to_string()),
            Err(err) => return Err(format!("audio_open_join_error: {err}")),
        };
        Ok(Some(session))
    }

    /// 绑定已成功打开的底层音频会话、广播最新状态并启动自然播完/硬件故障监视任务。
    fn attach_opened_session(&self, gen_id: u64, session: Arc<AudioEngineSession>) {
        let mut runtime_rx = session.subscribe_runtime_events();
        let snap = {
            let mut inner = self
                .inner
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if inner.generation != gen_id {
                let _ = session.stop();
                return;
            }
            let engine_status = self.engine.status();
            if let Some(dur) = engine_status
                .source_spec
                .as_ref()
                .and_then(|s| s.duration_seconds)
                && dur.is_finite()
                && dur > 0.0
            {
                inner.duration_seconds = dur;
            }
            if !inner.is_playing {
                let _ = session.pause();
            } else {
                // 重新同步最新音量/静音，防止加载期间用户调整过音量
                let factor = NativePlayerInner::effective_volume_factor(inner.volume, inner.muted);
                let _ = session.set_volume(factor);
            }
            inner.is_loading = false;
            inner.error = None;
            inner.active_session = Some(Arc::clone(&session));
            inner.last_os_media_bucket = Some((inner.position_seconds.max(0.0) as u64) / 5);
            inner.snapshot(engine_status, None)
        };

        self.emit_state(&snap);
        self.sync_os_media_controls(&snap, false);
        self.notify_spectrum_playback_changed();

        // 独立监听引擎自然播完 / 硬件异常事件，脱离 WebView 自动推进队列或触发热插拔恢复
        let watcher = self.clone();
        tauri::async_runtime::spawn(async move {
            loop {
                match runtime_rx.recv().await {
                    Ok(EngineRuntimeEvent::PlaybackStopped { generation, reason })
                        if generation == gen_id =>
                    {
                        watcher.on_session_stopped(gen_id, reason);
                        break;
                    }
                    Ok(_) => continue,
                    Err(EngineRecvError::Lagged(_)) => continue,
                    Err(EngineRecvError::Closed) => break,
                }
            }
        });
    }

    /// 检测到休眠唤醒或音频设备断连故障时，按无竞态代次切换触发有界自动恢复（最多 2 次，300ms -> 800ms）。
    fn trigger_output_fault_recovery(&self, faulted_gen: u64) -> bool {
        let plan_ctx = {
            let mut inner = self
                .inner
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if inner.generation != faulted_gen || !inner.is_playing || inner.is_loading {
                return false;
            }
            let Some(track) = inner
                .current_index
                .and_then(|idx| inner.queue.get(idx))
                .cloned()
            else {
                return false;
            };
            if let Some(session) = inner.active_session.as_ref()
                && let Some(pos) = session.current_position()
            {
                inner.position_seconds = pos.as_secs_f64();
            }
            let resume_pos = inner.position_seconds.max(0.0);
            let volume_factor =
                NativePlayerInner::effective_volume_factor(inner.volume, inner.muted);

            // 立即递增代次并中止受损会话，防止 tick_progress 与 runtime_rx 并发重复触发恢复
            inner.generation = inner.generation.saturating_add(1);
            let recovery_gen = inner.generation;
            inner.abort_active_handles();
            self.engine.stop_active();
            inner.is_loading = true;
            inner.error = None;
            let snap = inner.snapshot(self.engine.status(), None);
            (recovery_gen, track, volume_factor, resume_pos, snap)
        };

        let (recovery_gen, track, volume_factor, resume_pos, snap) = plan_ctx;
        log::info!(
            "detected audio output fault on generation {faulted_gen}; scheduling bounded recovery (gen={recovery_gen}, pos={resume_pos:.2}s)"
        );
        self.emit_state(&snap);

        let player = self.clone();
        tauri::async_runtime::spawn(async move {
            player
                .run_output_fault_recovery(recovery_gen, track, volume_factor, resume_pos)
                .await;
        });
        true
    }

    /// 异步执行声卡断连/休眠唤醒自动恢复：最多重试 2 次（300ms -> 800ms），原设备消失时自动回退系统默认设备。
    async fn run_output_fault_recovery(
        self,
        recovery_gen: u64,
        track: NativeQueueTrack,
        volume_factor: f32,
        resume_pos: f64,
    ) {
        let mut last_error: Option<String> = None;

        for attempt in 0..MAX_DEVICE_RECOVERY_ATTEMPTS {
            let backoff_ms = DEVICE_RECOVERY_BACKOFF_MS[attempt as usize];
            let _ = tauri::async_runtime::spawn_blocking(move || {
                std::thread::sleep(Duration::from_millis(backoff_ms));
            })
            .await;

            if self.shutdown_flag.load(Ordering::Acquire) {
                return;
            }
            let still_valid = {
                let inner = self
                    .inner
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                inner.generation == recovery_gen && inner.is_playing
            };
            if !still_valid {
                return;
            }

            let engine_for_probe = Arc::clone(&self.engine);
            let available_devices =
                tauri::async_runtime::spawn_blocking(move || engine_for_probe.list_devices())
                    .await
                    .unwrap_or_default();
            let configured_device = self.engine.status().configured_device;

            match resolve_device_recovery_plan(
                attempt,
                configured_device.as_deref(),
                &available_devices,
            ) {
                DeviceRecoveryPlan::Reconnect {
                    fallback_to_default,
                    ..
                } => {
                    if fallback_to_default {
                        log::info!(
                            "configured audio device unavailable after fault; falling back to system default device"
                        );
                        self.engine.set_output_device(None);
                    }
                    let resume_opt = if resume_pos > 0.5 {
                        Some(resume_pos)
                    } else {
                        None
                    };
                    match self
                        .prepare_and_open_session(
                            recovery_gen,
                            track.clone(),
                            volume_factor,
                            resume_opt,
                        )
                        .await
                    {
                        Ok(Some(session)) => {
                            log::info!(
                                "audio output recovered on attempt {} at {:.2}s",
                                attempt + 1,
                                resume_pos
                            );
                            self.attach_opened_session(recovery_gen, session);
                            return;
                        }
                        Ok(None) => return,
                        Err(err) => {
                            log::warn!("audio recovery attempt {} failed: {err}", attempt + 1);
                            last_error = Some(err);
                        }
                    }
                }
                DeviceRecoveryPlan::NoDeviceAvailable { can_retry, .. } => {
                    log::warn!(
                        "no audio output devices detected on recovery attempt {}",
                        attempt + 1
                    );
                    last_error = Some("未检测到可用音频输出设备".to_string());
                    if !can_retry {
                        break;
                    }
                }
                DeviceRecoveryPlan::Exhausted => break,
            }
        }

        let message = match last_error {
            Some(detail) if !detail.trim().is_empty() => {
                format!("音频输出设备已断开，自动恢复失败（{detail}），已暂停播放")
            }
            _ => "音频输出设备已断开，自动恢复失败，请检查声卡连接后重新播放".to_string(),
        };
        self.record_load_error(recovery_gen, message);
    }

    /// 处理播放会话结束（`NaturalEof` 自动推进队列，硬件断连 `BackendAborted` 触发有界恢复，其余上报错误）。
    fn on_session_stopped(&self, gen_id: u64, reason: EngineStopReason) {
        match reason {
            EngineStopReason::NaturalEof => {
                let (finished_id, next_idx) = {
                    let mut inner = self
                        .inner
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    if inner.generation != gen_id {
                        return;
                    }
                    let finished_id = inner
                        .current_index
                        .and_then(|idx| inner.queue.get(idx))
                        .map(|t| t.id);
                    let next_idx = inner.next_index_on_eof();
                    if let Some(idx) = next_idx {
                        inner.current_index = Some(idx);
                    } else {
                        inner.is_playing = false;
                        inner.is_loading = false;
                        inner.position_seconds = 0.0;
                        inner.last_os_media_bucket = None;
                        inner.abort_active_handles();
                    }
                    (finished_id, next_idx)
                };

                if next_idx.is_some() {
                    let _ = self.start_current_track(None, finished_id);
                } else {
                    let snap = {
                        let inner = self
                            .inner
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner());
                        inner.snapshot(self.engine.status(), finished_id)
                    };
                    self.emit_state(&snap);
                    self.sync_os_media_controls(&snap, true);
                    self.notify_spectrum_playback_changed();
                }
            }
            EngineStopReason::BackendAborted => {
                let output_faulted = {
                    let inner = self
                        .inner
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    inner.generation == gen_id
                        && inner.is_playing
                        && inner
                            .active_session
                            .as_ref()
                            .is_some_and(|s| s.has_output_fault())
                };
                if output_faulted && self.trigger_output_fault_recovery(gen_id) {
                    return;
                }
                self.record_load_error(gen_id, "audio_backend_aborted".to_string());
            }
            EngineStopReason::UserStop => {}
        }
    }

    /// 记录指定代次的加载或播放错误（过期代次静默忽略）。
    fn record_load_error(&self, gen_id: u64, message: String) {
        let snap = {
            let mut inner = self
                .inner
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if inner.generation != gen_id {
                return;
            }
            inner.is_playing = false;
            inner.is_loading = false;
            inner.error = Some(message);
            inner.abort_active_handles();
            inner.snapshot(self.engine.status(), None)
        };
        self.emit_state(&snap);
        self.sync_os_media_controls(&snap, false);
        self.notify_spectrum_playback_changed();
    }

    /// 后台 4Hz 进度轮询并广播状态快照；同步检测底层声卡断连故障并按 5 秒分桶刷新 OS 媒体中心进度。
    fn tick_progress(&self) {
        let mut faulted_gen: Option<u64> = None;
        let mut should_sync_os_media = false;
        let snap = {
            let mut inner = self
                .inner
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if !inner.is_playing || inner.is_loading {
                return;
            }
            let Some(session) = inner.active_session.clone() else {
                return;
            };
            if let Some(pos) = session.current_position() {
                inner.position_seconds = pos.as_secs_f64();
            }
            if session.has_output_fault() {
                faulted_gen = Some(inner.generation);
                None
            } else {
                let bucket = (inner.position_seconds.max(0.0) as u64) / 5;
                if inner.last_os_media_bucket != Some(bucket) {
                    inner.last_os_media_bucket = Some(bucket);
                    should_sync_os_media = true;
                }
                Some(inner.snapshot(self.engine.status(), None))
            }
        };

        if let Some(gen_id) = faulted_gen {
            let _ = self.trigger_output_fault_recovery(gen_id);
            return;
        }
        if let Some(snap) = snap {
            self.emit_state(&snap);
            if should_sync_os_media {
                self.sync_os_media_controls(&snap, false);
            }
        }
    }

    /// 通过 `tauri-specta` 向已存活窗口广播播放状态事件（无 WebView 时静默忽略）。
    fn emit_state(&self, snap: &DesktopPlaybackStateEvent) {
        let app = self
            .app_handle
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        if let Some(handle) = app {
            let _ = snap.emit(&handle);
        }
    }

    /// 在 Rust 层直驱同步 OS 媒体控制中心（确保主 WebView 销毁后系统媒体卡片仍实时更新）。
    fn sync_os_media_controls(&self, snap: &DesktopPlaybackStateEvent, stopped: bool) {
        let app = self
            .app_handle
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        let Some(handle) = app else {
            return;
        };
        let Some(media_controls) = handle.try_state::<OsMediaControlsState>() else {
            return;
        };
        let track = {
            let inner = self
                .inner
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            inner
                .current_index
                .and_then(|idx| inner.queue.get(idx))
                .cloned()
        };
        let payload = build_native_media_metadata_payload(track.as_ref(), snap, stopped);
        let _ = media_controls.update(&payload);
    }
}

/// 构造由 Rust 原生播放器直驱 OS 媒体控制中心（SMTC / MPRIS / Now Playing）的元数据载荷。
///
/// # 参数
/// - `track`：当前队列激活曲目（无曲目时视为停止态）
/// - `snap`：最新播放状态快照
/// - `stopped`：是否明确停止播放（为 `true` 时将 `title` 置空以切换到 `MediaPlayback::Stopped`）
///
/// # 返回值
/// - `MediaMetadataPayload`：可直接提交给 `OsMediaControlsState::update` 的载荷
pub fn build_native_media_metadata_payload(
    track: Option<&NativeQueueTrack>,
    snap: &DesktopPlaybackStateEvent,
    stopped: bool,
) -> MediaMetadataPayload {
    if stopped {
        return MediaMetadataPayload {
            title: None,
            artist: None,
            album: None,
            cover_url: None,
            is_playing: false,
            position_seconds: None,
            duration_seconds: None,
        };
    }
    let Some(track) = track else {
        return MediaMetadataPayload {
            title: None,
            artist: None,
            album: None,
            cover_url: None,
            is_playing: false,
            position_seconds: None,
            duration_seconds: None,
        };
    };

    let cover_url = track
        .artwork_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .or_else(|| derive_artwork_url_from_stream_url(&track.stream_url, track.id));

    let duration_seconds = if snap.duration_seconds.is_finite() && snap.duration_seconds > 0.0 {
        Some(snap.duration_seconds)
    } else {
        track.duration_seconds.filter(|v| v.is_finite() && *v > 0.0)
    };

    MediaMetadataPayload {
        title: Some(track.title.clone()),
        artist: Some(track.artist.clone()),
        album: track.album.clone(),
        cover_url,
        is_playing: snap.is_playing,
        position_seconds: Some(snap.position_seconds.max(0.0)),
        duration_seconds,
    }
}

/// 当队列项未显式携带 `artwork_url` 时，从 HTTP `stream_url` 推算同源封面地址。
fn derive_artwork_url_from_stream_url(stream_url: &str, song_id: i64) -> Option<String> {
    if song_id <= 0 {
        return None;
    }
    let trimmed = stream_url.trim();
    let scheme_end = trimmed.find("://")?;
    let after_scheme = &trimmed[scheme_end + 3..];
    let origin_len = after_scheme
        .find(['/', '?', '#'])
        .map(|idx| scheme_end + 3 + idx)
        .unwrap_or(trimmed.len());
    let origin = &trimmed[..origin_len];
    if origin.len() <= scheme_end + 3 {
        return None;
    }
    Some(format!("{origin}/api/library/songs/{song_id}/artwork"))
}

/// 统一派发桌面端播控动作（托盘 / 全局媒体快捷键 / OS 媒体中心 / 桌面歌词窗）：
/// - 原生播放器处于活动归属态时直接在 Rust 层执行（脱离 WebView 独立生效，避免双触发）；
/// - 否则转发 `DesktopMediaActionEvent` 给前端播控层（供浏览器音频或远端主机遥控模式处理）。
pub fn dispatch_media_action(app: &AppHandle, action: DesktopMediaAction) {
    if let Some(native) = app.try_state::<NativePlayerState>()
        && native.handle_media_action(action)
    {
        return;
    }
    let _ = DesktopMediaActionEvent { action }.emit(app);
}

/// 从 HTTP `Content-Type` 推断 Symphonia 格式扩展名提示。
pub(crate) fn infer_ext_from_content_type(content_type: &str) -> Option<&'static str> {
    let mime = content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    match mime.as_str() {
        "audio/flac" | "audio/x-flac" => Some("flac"),
        "audio/mpeg" | "audio/mp3" => Some("mp3"),
        "audio/mp4" | "audio/aac" | "audio/x-m4a" | "audio/m4a" => Some("m4a"),
        "audio/ogg" | "application/ogg" => Some("ogg"),
        "audio/wav" | "audio/x-wav" | "audio/wave" => Some("wav"),
        "audio/aiff" | "audio/x-aiff" => Some("aiff"),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StreamCachePlan {
    pub(crate) profile_id: String,
    pub(crate) quality: OfflineCacheQuality,
    pub(crate) format: OfflineCacheFormat,
    pub(crate) max_auto_cache_bytes: u64,
}

/// 根据当前播放曲目与桌面偏好快照决定是否启用「边播边存」以及目标音质/封装/Auto LRU 上限。
pub(crate) fn resolve_stream_cache_plan(
    track: &NativeQueueTrack,
    prefs: &DesktopPrefs,
) -> Option<StreamCachePlan> {
    if track.auto_cache_on_play == Some(false) {
        return None;
    }
    let profile_id = track
        .profile_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let profile = prefs.remote_profiles.iter().find(|p| p.id == profile_id);
    let effective_mode = profile
        .map(|p| p.auto_cache_mode)
        .unwrap_or(prefs.auto_cache_mode);
    if effective_mode != AutoCacheMode::Auto {
        return None;
    }
    let (def_quality, def_format, def_max_bytes) = default_cache_policy();
    Some(StreamCachePlan {
        profile_id: profile_id.to_string(),
        quality: track
            .cache_quality
            .or_else(|| profile.map(|p| p.cache_quality))
            .unwrap_or(def_quality),
        format: track
            .cache_format
            .or_else(|| profile.map(|p| p.cache_format))
            .unwrap_or(def_format),
        max_auto_cache_bytes: profile
            .map(|p| p.max_auto_cache_bytes)
            .unwrap_or(def_max_bytes),
    })
}

/// 从流 URL 路径提取可选扩展名提示。
pub(crate) fn infer_ext_from_url(url: &str) -> Option<String> {
    let without_query = url.split(['?', '#']).next().unwrap_or(url);
    Path::new(without_query)
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.trim().to_ascii_lowercase())
        .filter(|ext| !ext.is_empty() && ext.len() <= 8)
}

#[cfg(test)]
mod tests;
