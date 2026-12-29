pub mod decoder;
pub mod meter;
pub mod output;
pub mod resampler;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::Duration;

use ringbuf::HeapRb;
use ringbuf::traits::{Observer, Producer, Split};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;
use utoipa::ToSchema;

use crate::core::config::settings::Settings;
use crate::core::error::{MeloError, MeloResult};
pub use crate::domain::player::audio_engine::decoder::AudioStreamSpec;
use crate::domain::player::audio_engine::decoder::SymphoniaTrackDecoder;
use crate::domain::player::audio_engine::meter::AudioLevelMeter;
pub use crate::domain::player::audio_engine::meter::AudioLevelSnapshot;
pub use crate::domain::player::audio_engine::output::AudioOutputDeviceInfo;
use crate::domain::player::audio_engine::output::{
    AudioCallbackState, list_output_devices, open_cpal_output,
};
use crate::domain::player::audio_engine::resampler::PcmResampler;
use crate::domain::player::backend::{
    PlaybackBackend, PlaybackSessionHandle, PlaybackStartRequest,
};
use crate::domain::player::runtime::{
    PlaybackRuntimeEvent, PlaybackRuntimeReceiver, PlaybackStopReason,
};

/// 音频输出引擎实时状态快照（供 API / UI 展示采样率、位深、独占状态与输出设备）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct AudioEngineStatus {
    /// 期望输出设备名称（None 表示系统默认）。
    pub configured_device: Option<String>,
    /// 实际打开的设备名称。
    pub active_device: Option<String>,
    /// 是否开启独占 / Bit-Perfect 模式配置。
    pub exclusive_mode: bool,
    /// 当前流是否真实处于独占/同频直出状态。
    pub exclusive_active: bool,
    /// 当前源音频流规格。
    pub source_spec: Option<AudioStreamSpec>,
    /// 实际硬件输出采样率（Hz）。
    pub output_sample_rate: Option<u32>,
    /// 实际硬件输出声道数。
    pub output_channels: Option<u16>,
    /// 当前是否经过了 `rubato` 重采样。
    pub resampled: bool,
}

/// 发往解码线程的控制指令。
enum DecodeControl {
    Seek(Duration),
    PreloadNext { path: PathBuf, generation: u64 },
    Stop,
}

/// 活跃播放线程的内部共享句柄。
struct ActiveEngineWorker {
    generation: u64,
    control_tx: mpsc::Sender<DecodeControl>,
    cb_state: Arc<AudioCallbackState>,
    stop_flag: Arc<AtomicBool>,
    output_sample_rate: u32,
    base_position_ms: Arc<AtomicU64>,
    runtime_tx: broadcast::Sender<PlaybackRuntimeEvent>,
}

/// 纯 Rust 高音质音频播放后端（`symphonia 0.6 + cpal 0.18 + rubato 5.2 + ringbuf 0.6`）。
///
/// 管线：独立解码线程 → `rubato` 高精度重采样（同频零拷贝透传）→ 原子电平抽头 → 无锁 SPSC 环形缓冲 → `cpal` 实时回调。
pub struct AudioEngineBackend {
    exclusive_mode: AtomicBool,
    configured_device: Mutex<Option<String>>,
    status: Arc<Mutex<AudioEngineStatus>>,
    meter: Arc<AudioLevelMeter>,
    active: Arc<Mutex<Option<Arc<ActiveEngineWorker>>>>,
    active_generation: Arc<AtomicU64>,
}

impl AudioEngineBackend {
    /// 根据全局配置构造纯 Rust 音频引擎后端（不强制在构造时打开声卡，便于无声卡/远程环境启动）。
    pub fn new(settings: &Settings) -> Self {
        let configured_device = settings
            .player
            .output_device
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let exclusive_mode = settings.player.exclusive_mode;
        Self {
            exclusive_mode: AtomicBool::new(exclusive_mode),
            configured_device: Mutex::new(configured_device.clone()),
            status: Arc::new(Mutex::new(AudioEngineStatus {
                configured_device,
                exclusive_mode,
                ..AudioEngineStatus::default()
            })),
            meter: Arc::new(AudioLevelMeter::default()),
            active: Arc::new(Mutex::new(None)),
            active_generation: Arc::new(AtomicU64::new(0)),
        }
    }

    /// 枚举当前主机所有音频输出设备。
    pub fn list_devices(&self) -> Vec<AudioOutputDeviceInfo> {
        list_output_devices()
    }

    /// 读取当前引擎状态快照。
    pub fn status(&self) -> AudioEngineStatus {
        self.status
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// 读取当前实时音频电平/频谱快照。
    pub fn level_snapshot(&self) -> AudioLevelSnapshot {
        self.meter.snapshot()
    }

    /// 运行时切换独占 / Bit-Perfect 输出模式（下次切歌或重开会话立即生效）。
    pub fn set_exclusive_mode(&self, enabled: bool) {
        self.exclusive_mode.store(enabled, Ordering::Relaxed);
        let mut status = self
            .status
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        status.exclusive_mode = enabled;
    }

    /// 运行时切换目标输出设备名称/ID（None 表示恢复系统默认设备）。
    pub fn set_output_device(&self, device: Option<String>) {
        let normalized = device
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        *self
            .configured_device
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = normalized.clone();
        let mut status = self
            .status
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        status.configured_device = normalized;
    }

    /// 预排队下一首用于 Gapless 无缝衔接的曲目。
    pub fn preload_next(&self, path: PathBuf, generation: u64) {
        if let Some(worker) = self
            .active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
        {
            let _ = worker
                .control_tx
                .send(DecodeControl::PreloadNext { path, generation });
        }
    }

    /// 停止并清理旧活跃播放工作线程。
    fn stop_active_worker(&self) {
        if let Some(previous) = self
            .active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
        {
            previous.stop_flag.store(true, Ordering::Release);
            previous.cb_state.paused.store(true, Ordering::Relaxed);
            let _ = previous.control_tx.send(DecodeControl::Stop);
        }
        self.meter.reset();
    }
}

/// 单次播放会话控制句柄。
struct AudioEngineSession {
    worker: Arc<ActiveEngineWorker>,
    meter: Arc<AudioLevelMeter>,
    active: Arc<Mutex<Option<Arc<ActiveEngineWorker>>>>,
}

impl PlaybackSessionHandle for AudioEngineSession {
    fn pause(&self) -> MeloResult<()> {
        self.worker.cb_state.paused.store(true, Ordering::Relaxed);
        self.meter.reset();
        Ok(())
    }

    fn resume(&self) -> MeloResult<()> {
        self.worker.cb_state.paused.store(false, Ordering::Relaxed);
        Ok(())
    }

    fn stop(&self) -> MeloResult<()> {
        self.worker.stop_flag.store(true, Ordering::Release);
        self.worker.cb_state.paused.store(true, Ordering::Relaxed);
        let _ = self.worker.control_tx.send(DecodeControl::Stop);
        self.meter.reset();
        let mut active = self
            .active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if active
            .as_ref()
            .is_some_and(|cur| cur.generation == self.worker.generation)
        {
            *active = None;
        }
        Ok(())
    }

    fn subscribe_runtime_events(&self) -> PlaybackRuntimeReceiver {
        self.worker.runtime_tx.subscribe()
    }

    fn current_position(&self) -> Option<Duration> {
        let rate = self.worker.output_sample_rate;
        if rate == 0 {
            return None;
        }
        let base_ms = self.worker.base_position_ms.load(Ordering::Relaxed);
        let played_frames = self.worker.cb_state.played_frames.load(Ordering::Relaxed);
        let played_secs = played_frames as f64 / f64::from(rate);
        Some(Duration::from_millis(base_ms) + Duration::from_secs_f64(played_secs))
    }

    fn set_volume(&self, factor: f32) -> MeloResult<()> {
        self.worker.cb_state.set_volume(factor);
        Ok(())
    }

    fn seek(&self, position: Duration) -> MeloResult<()> {
        self.worker
            .control_tx
            .send(DecodeControl::Seek(position))
            .map_err(|_| MeloError::Message("audio_worker_channel_closed".to_string()))
    }
}

impl PlaybackBackend for AudioEngineBackend {
    fn backend_name(&self) -> &'static str {
        "native"
    }

    fn start_session(
        &self,
        request: PlaybackStartRequest,
    ) -> MeloResult<Box<dyn PlaybackSessionHandle>> {
        self.stop_active_worker();

        let decoder = SymphoniaTrackDecoder::open(&request.path)?;
        let source_spec = decoder.spec().clone();
        let exclusive = self.exclusive_mode.load(Ordering::Relaxed);
        let preferred_device = self
            .configured_device
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();

        // 环形缓冲容量约 500ms（按最高 192kHz 双声道留足抖动余量）
        let rb_capacity = (usize::from(source_spec.channels.max(2))
            * (source_spec.sample_rate as usize / 2))
            .max(48_000 * 2);
        let rb = HeapRb::<f32>::new(rb_capacity);
        let (producer, consumer) = rb.split();

        let cb_state = Arc::new(AudioCallbackState::new(request.volume_factor, exclusive));
        let opened = open_cpal_output(
            preferred_device.as_deref(),
            source_spec.sample_rate,
            source_spec.channels,
            exclusive,
            consumer,
            Arc::clone(&cb_state),
        )?;

        let out_rate = opened.sample_rate;
        let out_channels = opened.channels;
        let resampled = source_spec.sample_rate != out_rate;
        let resampler =
            PcmResampler::new(source_spec.sample_rate, out_rate, usize::from(out_channels))?;

        self.meter
            .set_stream_info(out_rate, opened.exclusive_active);
        {
            let mut status = self
                .status
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            status.active_device = Some(opened.device_name.clone());
            status.exclusive_active = opened.exclusive_active;
            status.source_spec = Some(source_spec.clone());
            status.output_sample_rate = Some(out_rate);
            status.output_channels = Some(out_channels);
            status.resampled = resampled;
        }

        let (control_tx, control_rx) = mpsc::channel();
        let (runtime_tx, _) = broadcast::channel(16);
        let stop_flag = Arc::new(AtomicBool::new(false));
        let base_position_ms = Arc::new(AtomicU64::new(0));

        self.active_generation
            .store(request.generation, Ordering::SeqCst);

        let worker = Arc::new(ActiveEngineWorker {
            generation: request.generation,
            control_tx,
            cb_state: Arc::clone(&cb_state),
            stop_flag: Arc::clone(&stop_flag),
            output_sample_rate: out_rate,
            base_position_ms: Arc::clone(&base_position_ms),
            runtime_tx: runtime_tx.clone(),
        });

        *self
            .active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(Arc::clone(&worker));

        spawn_decode_thread(
            decoder,
            resampler,
            opened,
            producer,
            control_rx,
            cb_state,
            stop_flag,
            base_position_ms,
            Arc::clone(&self.meter),
            Arc::clone(&self.active_generation),
            request.generation,
            runtime_tx,
        );

        Ok(Box::new(AudioEngineSession {
            worker,
            meter: Arc::clone(&self.meter),
            active: Arc::clone(&self.active),
        }))
    }
}

/// 将源声道 PCM 适配为输出设备声道数（支持单声道→立体声、多声道下混立体声）。
pub(crate) fn remix_channels(
    input: &[f32],
    src_channels: usize,
    dst_channels: usize,
    out: &mut Vec<f32>,
) {
    out.clear();
    if src_channels == dst_channels {
        out.extend_from_slice(input);
        return;
    }
    if src_channels == 0 || dst_channels == 0 {
        return;
    }
    let frames = input.len() / src_channels;
    out.reserve(frames * dst_channels);
    for frame in input.chunks_exact(src_channels) {
        if src_channels == 1 && dst_channels == 2 {
            out.push(frame[0]);
            out.push(frame[0]);
        } else if dst_channels == 1 {
            let sum: f32 = frame.iter().copied().sum();
            out.push(sum / src_channels as f32);
        } else {
            for ch in 0..dst_channels {
                out.push(frame.get(ch).copied().unwrap_or(frame[0]));
            }
        }
    }
}

/// 启动独立后台解码与重采样线程，驱动 `ringbuf` 生产者与 Gapless 衔接。
#[allow(clippy::too_many_arguments)]
fn spawn_decode_thread(
    mut decoder: SymphoniaTrackDecoder,
    mut resampler: PcmResampler,
    _opened_stream: output::OpenedAudioOutput,
    mut producer: ringbuf::HeapProd<f32>,
    control_rx: mpsc::Receiver<DecodeControl>,
    cb_state: Arc<AudioCallbackState>,
    stop_flag: Arc<AtomicBool>,
    base_position_ms: Arc<AtomicU64>,
    meter: Arc<AudioLevelMeter>,
    active_generation: Arc<AtomicU64>,
    mut current_generation: u64,
    runtime_tx: broadcast::Sender<PlaybackRuntimeEvent>,
) {
    let out_rate = _opened_stream.sample_rate;
    let out_channels = usize::from(_opened_stream.channels.max(1));

    thread::Builder::new()
        .name(format!("melo-audio-decode-{current_generation}"))
        .spawn(move || {
            let _keep_stream_alive = _opened_stream;
            let mut remixed = Vec::with_capacity(8192);
            let mut resampled_buf = Vec::with_capacity(8192);
            let mut preloaded_next: Option<(PathBuf, u64)> = None;

            loop {
                if stop_flag.load(Ordering::Acquire) {
                    return;
                }

                // 排空控制指令（Seek / PreloadNext / Stop）
                while let Ok(cmd) = control_rx.try_recv() {
                    match cmd {
                        DecodeControl::Stop => return,
                        DecodeControl::PreloadNext { path, generation } => {
                            preloaded_next = Some((path, generation));
                        }
                        DecodeControl::Seek(target) => {
                            if let Ok(actual) = decoder.seek(target) {
                                resampler.reset();
                                base_position_ms
                                    .store(actual.as_millis() as u64, Ordering::Relaxed);
                                cb_state.played_frames.store(0, Ordering::Relaxed);
                            }
                        }
                    }
                }

                if cb_state.paused.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_millis(15));
                    continue;
                }

                // 如果环形缓冲接近满载则短暂休眠让声卡消费，避免忙等占满 CPU
                if producer.vacant_len() < out_channels * 2048 {
                    thread::sleep(Duration::from_millis(8));
                    continue;
                }

                let src_ch = usize::from(decoder.spec().channels.max(1));
                match decoder.next_pcm_packet() {
                    Ok(Some(pcm)) => {
                        remix_channels(pcm, src_ch, out_channels, &mut remixed);
                        resampled_buf.clear();
                        if resampler
                            .process_interleaved(&remixed, &mut resampled_buf)
                            .is_err()
                        {
                            break;
                        }
                        meter.observe_interleaved(&resampled_buf, out_channels);
                        push_all_blocking(&mut producer, &resampled_buf, &stop_flag, &control_rx);
                    }
                    Ok(None) => {
                        // 冲刷尾部重采样残留帧
                        resampled_buf.clear();
                        let _ = resampler.flush(&mut resampled_buf);
                        if !resampled_buf.is_empty() {
                            push_all_blocking(
                                &mut producer,
                                &resampled_buf,
                                &stop_flag,
                                &control_rx,
                            );
                        }

                        // Gapless 无缝衔接：若已预排队下一首且可打开，无缝续播并通知上层切曲
                        if let Some((next_path, next_gen)) = preloaded_next.take()
                            && let Ok(next_decoder) = SymphoniaTrackDecoder::open(&next_path)
                            && let Ok(next_resampler) = PcmResampler::new(
                                next_decoder.spec().sample_rate,
                                out_rate,
                                out_channels,
                            )
                        {
                            let finished_gen = current_generation;
                            decoder = next_decoder;
                            resampler = next_resampler;
                            current_generation = next_gen;
                            base_position_ms.store(0, Ordering::Relaxed);
                            cb_state.played_frames.store(0, Ordering::Relaxed);
                            let _ = runtime_tx.send(PlaybackRuntimeEvent::PlaybackStopped {
                                generation: finished_gen,
                                reason: PlaybackStopReason::NaturalEof,
                            });
                            continue;
                        }

                        // 无下一首时等待声卡播完环形缓冲内最后几百毫秒音频再发出 NaturalEof
                        cb_state.decoder_finished.store(true, Ordering::Release);
                        while !cb_state.playback_drained.load(Ordering::Acquire)
                            && !stop_flag.load(Ordering::Acquire)
                        {
                            thread::sleep(Duration::from_millis(15));
                        }
                        meter.reset();
                        if !stop_flag.load(Ordering::Acquire)
                            && active_generation.load(Ordering::SeqCst) == current_generation
                        {
                            let _ = runtime_tx.send(PlaybackRuntimeEvent::PlaybackStopped {
                                generation: current_generation,
                                reason: PlaybackStopReason::NaturalEof,
                            });
                        }
                        return;
                    }
                    Err(err) => {
                        tracing::error!(
                            target: "melo::player::audio_engine",
                            error = %err,
                            "audio decode thread aborted"
                        );
                        meter.reset();
                        if !stop_flag.load(Ordering::Acquire)
                            && active_generation.load(Ordering::SeqCst) == current_generation
                        {
                            let _ = runtime_tx.send(PlaybackRuntimeEvent::PlaybackStopped {
                                generation: current_generation,
                                reason: PlaybackStopReason::BackendAborted,
                            });
                        }
                        return;
                    }
                }
            }
        })
        .expect("failed to spawn melo audio decode thread");
}

/// 将一段样本全部写入无锁环形缓冲，写满时温和让出 CPU，遇到 Stop 立刻退出。
fn push_all_blocking(
    producer: &mut ringbuf::HeapProd<f32>,
    samples: &[f32],
    stop_flag: &AtomicBool,
    _control_rx: &mpsc::Receiver<DecodeControl>,
) {
    let mut offset = 0usize;
    while offset < samples.len() && !stop_flag.load(Ordering::Acquire) {
        let written = producer.push_slice(&samples[offset..]);
        offset += written;
        if offset < samples.len() {
            thread::sleep(Duration::from_millis(5));
        }
    }
}

#[cfg(test)]
mod tests;
