use std::sync::Arc;

use crate::core::config::settings::{PlayerSettings, Settings};
use crate::core::error::MeloResult;
use crate::domain::player::audio_engine::AudioEngineBackend;
use crate::domain::player::backend::PlaybackBackend;
use crate::domain::player::resolver::{BackendAvailability, BackendResolver};

/// 配置解析后的具体后端选择。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendChoice {
    /// 纯 Rust 原生高音质播放引擎（`symphonia + cpal + rubato`）。
    Native,
}

/// 构造完成的播放后端和其对应提示信息。
pub struct BuiltBackend {
    /// 最终构造出的播放后端（trait 对象）。
    pub backend: Arc<dyn PlaybackBackend>,
    /// 纯 Rust 原生引擎具体引用（供设备切换、独占模式与电平抽头调用）。
    pub audio_engine: Option<Arc<AudioEngineBackend>>,
    /// 需要对用户展示的后端提示信息。
    pub notice: Option<String>,
}

/// 根据配置和环境探测结果解析后端选择。
pub fn resolve_backend_choice(
    settings: &PlayerSettings,
    native_available: impl Fn() -> bool,
) -> MeloResult<BackendChoice> {
    let resolved = BackendResolver.resolve_choice(
        settings,
        BackendAvailability {
            native: native_available(),
        },
    )?;
    Ok(resolved.choice)
}

/// 根据显式后端选择构造具体播放后端。
pub fn build_backend_for_choice(
    choice: BackendChoice,
    settings: &Settings,
) -> MeloResult<Arc<dyn PlaybackBackend>> {
    match choice {
        BackendChoice::Native => Ok(Arc::new(AudioEngineBackend::new(settings))),
    }
}

/// 根据当前配置构造具体播放后端。
pub fn build_backend(settings: &Settings) -> MeloResult<BuiltBackend> {
    let resolver = BackendResolver;
    let availability = BackendAvailability { native: true };
    let resolved = resolver.resolve_choice(&settings.player, availability)?;
    match resolved.choice {
        BackendChoice::Native => {
            let engine = Arc::new(AudioEngineBackend::new(settings));
            Ok(BuiltBackend {
                backend: engine.clone(),
                audio_engine: Some(engine),
                notice: resolved.notice,
            })
        }
    }
}

#[cfg(test)]
mod tests;
