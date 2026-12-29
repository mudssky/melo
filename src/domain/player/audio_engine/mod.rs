pub mod decoder;
pub mod meter;
pub mod output;
mod pump;
pub mod resampler;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use ringbuf::HeapRb;
use ringbuf::traits::Split;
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
use crate::domain::player::runtime::{PlaybackRuntimeEvent, PlaybackRuntimeReceiver};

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
    Seek {
        target: Duration,
        deadline: Instant,
        reply: mpsc::Sender<MeloResult<Duration>>,
    },
    PreloadNext {
        path: PathBuf,
        generation: u64,
    },
    Stop,
}

/// 活跃播放线程的内部共享句柄。
struct ActiveEngineWorker {
    generation: u64,
    control_tx: mpsc::Sender<DecodeControl>,
    cb_state: Arc<AudioCallbackState>,
    stop_flag: AtomicBool,
    output_sample_rate: u32,
    base_position_ms: AtomicU64,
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
    initial_receiver: Mutex<Option<PlaybackRuntimeReceiver>>,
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
        self.initial_receiver
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .take()
            .unwrap_or_else(|| self.worker.runtime_tx.subscribe())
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
        self.seek_confirmed(position).map(|_| ())
    }

    fn seek_confirmed(&self, target: Duration) -> MeloResult<Duration> {
        let (reply, result) = mpsc::channel();
        let timeout = Duration::from_secs(3);
        self.worker
            .control_tx
            .send(DecodeControl::Seek {
                target,
                deadline: Instant::now() + timeout,
                reply,
            })
            .map_err(|_| MeloError::Message("audio_worker_channel_closed".to_string()))?;
        result
            .recv_timeout(timeout)
            .map_err(|err| MeloError::Message(format!("audio_seek_unconfirmed: {err}")))?
    }
}

impl Drop for AudioEngineSession {
    fn drop(&mut self) {
        // 宿主未显式 stop 就释放时，解码线程也不得在暂停或缓冲区满状态下永久等待。
        self.worker.stop_flag.store(true, Ordering::Release);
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
        // 在启动解码线程前先订阅，避免极短曲目或打开失败时丢失首个事件。
        let (runtime_tx, runtime_rx) = broadcast::channel(16);
        self.active_generation
            .store(request.generation, Ordering::SeqCst);
        let worker = Arc::new(ActiveEngineWorker {
            generation: request.generation,
            control_tx,
            cb_state,
            stop_flag: AtomicBool::new(false),
            output_sample_rate: out_rate,
            base_position_ms: AtomicU64::new(0),
            runtime_tx,
        });
        let pump = pump::DecodePump {
            decoder,
            resampler,
            producer,
            control_rx,
            worker: Arc::clone(&worker),
            meter: Arc::clone(&self.meter),
            active_generation: Arc::clone(&self.active_generation),
            out_channels: usize::from(out_channels),
        };
        thread::Builder::new()
            .name(format!("melo-audio-decode-{}", request.generation))
            .spawn(move || {
                let _keep_stream_alive = opened;
                pump.run();
            })
            .map_err(|err| MeloError::Message(format!("audio_decode_thread_failed: {err}")))?;

        *self
            .active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(Arc::clone(&worker));

        Ok(Box::new(AudioEngineSession {
            initial_receiver: Mutex::new(Some(runtime_rx)),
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

#[cfg(test)]
mod tests;
