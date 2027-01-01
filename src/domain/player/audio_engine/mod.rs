//! 根仓纯 Rust 音频引擎薄适配层：直接复用共享 crate `melo-audio-engine`，
//! 仅桥接根仓 `Settings`、`PlaybackBackend` / `PlaybackSessionHandle` 与 `PlaybackRuntimeEvent`。

pub use melo_audio_engine::{
    AudioEngineStatus, AudioLevelSnapshot, AudioOutputDeviceInfo, AudioStreamSpec, decoder, meter,
    output, remix_channels, resampler,
};

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use melo_audio_engine::{
    AudioEngine, AudioEngineConfig, AudioEngineSession as CoreSession, AudioStartRequest,
    AudioStartSource, EngineRuntimeEvent, EngineStopReason,
};
use tokio::sync::broadcast;

use crate::core::config::settings::Settings;
use crate::core::error::MeloResult;
use crate::domain::player::backend::{
    PlaybackBackend, PlaybackSessionHandle, PlaybackStartRequest,
};
use crate::domain::player::runtime::{
    PlaybackRuntimeEvent, PlaybackRuntimeReceiver, PlaybackStopReason,
};

/// 映射共享引擎停止原因至根仓播放器运行时停止原因。
fn map_stop_reason(reason: EngineStopReason) -> PlaybackStopReason {
    match reason {
        EngineStopReason::NaturalEof => PlaybackStopReason::NaturalEof,
        EngineStopReason::UserStop => PlaybackStopReason::UserStop,
        EngineStopReason::BackendAborted => PlaybackStopReason::BackendAborted,
    }
}

/// 纯 Rust 高音质音频播放后端（薄适配封装 `melo_audio_engine::AudioEngine`）。
pub struct AudioEngineBackend {
    engine: AudioEngine,
}

impl AudioEngineBackend {
    /// 根据全局配置构造纯 Rust 音频引擎后端（不强制在构造时打开声卡，便于无声卡/远程环境启动）。
    pub fn new(settings: &Settings) -> Self {
        Self {
            engine: AudioEngine::new(AudioEngineConfig {
                output_device: settings.player.output_device.clone(),
                exclusive_mode: settings.player.exclusive_mode,
            }),
        }
    }

    /// 枚举当前主机所有音频输出设备。
    pub fn list_devices(&self) -> Vec<AudioOutputDeviceInfo> {
        self.engine.list_devices()
    }

    /// 读取当前引擎状态快照。
    pub fn status(&self) -> AudioEngineStatus {
        self.engine.status()
    }

    /// 读取当前实时音频电平/频谱快照。
    pub fn level_snapshot(&self) -> AudioLevelSnapshot {
        self.engine.level_snapshot()
    }

    /// 运行时切换独占 / Bit-Perfect 输出模式（下次切歌或重开会话立即生效）。
    pub fn set_exclusive_mode(&self, enabled: bool) {
        self.engine.set_exclusive_mode(enabled);
    }

    /// 运行时切换目标输出设备名称/ID（None 表示恢复系统默认设备）。
    pub fn set_output_device(&self, device: Option<String>) {
        self.engine.set_output_device(device);
    }

    /// 预排队下一首用于 Gapless 无缝衔接的曲目。
    pub fn preload_next(&self, path: PathBuf, generation: u64) {
        self.engine.preload_next(path, generation);
    }
}

/// 单次播放会话控制句柄（桥接 `melo_audio_engine::AudioEngineSession`）。
struct AudioEngineSession {
    inner: CoreSession,
    initial_receiver: Mutex<Option<PlaybackRuntimeReceiver>>,
    runtime_tx: broadcast::Sender<PlaybackRuntimeEvent>,
}

impl PlaybackSessionHandle for AudioEngineSession {
    fn pause(&self) -> MeloResult<()> {
        self.inner.pause().map_err(Into::into)
    }

    fn resume(&self) -> MeloResult<()> {
        self.inner.resume().map_err(Into::into)
    }

    fn stop(&self) -> MeloResult<()> {
        self.inner.stop().map_err(Into::into)
    }

    fn subscribe_runtime_events(&self) -> PlaybackRuntimeReceiver {
        self.initial_receiver
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .take()
            .unwrap_or_else(|| self.runtime_tx.subscribe())
    }

    fn current_position(&self) -> Option<Duration> {
        self.inner.current_position()
    }

    fn set_volume(&self, factor: f32) -> MeloResult<()> {
        self.inner.set_volume(factor).map_err(Into::into)
    }

    fn seek(&self, position: Duration) -> MeloResult<()> {
        self.inner.seek(position).map_err(Into::into)
    }

    fn seek_confirmed(&self, target: Duration) -> MeloResult<Duration> {
        self.inner.seek_confirmed(target).map_err(Into::into)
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
        let core_session = self.engine.start_session(AudioStartRequest {
            source: AudioStartSource::FilePath(request.path),
            generation: request.generation,
            volume_factor: request.volume_factor,
        })?;

        let mut engine_rx = core_session.subscribe_runtime_events();
        let (runtime_tx, runtime_rx) = broadcast::channel(16);
        let forward_tx = runtime_tx.clone();

        // 在异步运行时内零线程开销转发，无运行时上下文（纯同步单测）时优雅回退后台转发线程。
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                loop {
                    match engine_rx.recv().await {
                        Ok(EngineRuntimeEvent::PlaybackStopped { generation, reason }) => {
                            let _ = forward_tx.send(PlaybackRuntimeEvent::PlaybackStopped {
                                generation,
                                reason: map_stop_reason(reason),
                            });
                        }
                        Err(broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(broadcast::error::RecvError::Closed) => break,
                    }
                }
            });
        } else {
            let _ = std::thread::Builder::new()
                .name(format!("melo-audio-evt-{}", request.generation))
                .spawn(move || {
                    loop {
                        match engine_rx.blocking_recv() {
                            Ok(EngineRuntimeEvent::PlaybackStopped { generation, reason }) => {
                                let _ = forward_tx.send(PlaybackRuntimeEvent::PlaybackStopped {
                                    generation,
                                    reason: map_stop_reason(reason),
                                });
                            }
                            Err(broadcast::error::RecvError::Lagged(_)) => continue,
                            Err(broadcast::error::RecvError::Closed) => break,
                        }
                    }
                });
        }

        Ok(Box::new(AudioEngineSession {
            inner: core_session,
            initial_receiver: Mutex::new(Some(runtime_rx)),
            runtime_tx,
        }))
    }
}

#[cfg(test)]
mod tests;
