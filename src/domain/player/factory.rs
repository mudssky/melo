use std::sync::Arc;

use crate::core::config::settings::{PlayerSettings, Settings};
use crate::core::error::{MeloError, MeloResult};
use crate::domain::player::backend::PlaybackBackend;
use crate::domain::player::resolver::{BackendAvailability, BackendResolver};
use crate::domain::player::rodio_backend::RodioBackend;

/// 配置解析后的具体后端选择。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendChoice {
    /// 使用内置纯 Rust 音频播放后端（当前过渡期为 `rodio`，将在 M1 音频内核任务升级为 `symphonia + cpal`）。
    Rodio,
}

/// 构造完成的播放后端和其对应提示信息。
pub struct BuiltBackend {
    /// 最终构造出的播放后端。
    pub backend: Arc<dyn PlaybackBackend>,
    /// 需要对用户展示的后端提示信息。
    pub notice: Option<String>,
}

/// 根据配置和环境探测结果解析后端选择。
///
/// # 参数
/// - `settings`：播放器配置
/// - `native_available`：用于探测纯 Rust 音频后端是否可用的函数
///
/// # 返回值
/// - `MeloResult<BackendChoice>`：解析后的具体后端
pub fn resolve_backend_choice(
    settings: &PlayerSettings,
    native_available: impl Fn() -> bool,
) -> MeloResult<BackendChoice> {
    let resolved = BackendResolver.resolve_choice(
        settings,
        BackendAvailability {
            rodio: native_available(),
        },
    )?;
    Ok(resolved.choice)
}

/// 根据显式后端选择构造具体播放后端。
///
/// # 参数
/// - `choice`：已经解析完成的后端选择
/// - `_settings`：全局配置
///
/// # 返回值
/// - `MeloResult<Arc<dyn PlaybackBackend>>`：构造出的播放后端实例
pub fn build_backend_for_choice(
    choice: BackendChoice,
    _settings: &Settings,
) -> MeloResult<Arc<dyn PlaybackBackend>> {
    match choice {
        BackendChoice::Rodio => Ok(Arc::new(RodioBackend::new()?)),
    }
}

/// 根据当前配置构造具体播放后端。
///
/// # 参数
/// - `settings`：全局配置
///
/// # 返回值
/// - `MeloResult<BuiltBackend>`：可用的播放后端实例和提示信息
pub fn build_backend(settings: &Settings) -> MeloResult<BuiltBackend> {
    let resolver = BackendResolver;
    let availability = BackendAvailability { rodio: true };
    let resolved = resolver.resolve_choice(&settings.player, availability)?;
    Ok(BuiltBackend {
        backend: build_backend_for_choice(resolved.choice, settings)
            .map_err(|err| MeloError::Message(err.to_string()))?,
        notice: resolved.notice,
    })
}

#[cfg(test)]
mod tests;
