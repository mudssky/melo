use crate::core::config::settings::PlayerSettings;
use crate::core::error::{MeloError, MeloResult};
use crate::domain::player::factory::BackendChoice;

/// 描述当前运行环境里各播放器后端的可用性。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackendAvailability {
    /// 纯 Rust 内置播放后端是否可用。
    pub rodio: bool,
}

/// 解析后的具体后端选择结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedBackendChoice {
    /// 最终选中的后端。
    pub choice: BackendChoice,
    /// 需要对用户展示的回退提示。
    pub notice: Option<String>,
}

/// 后端解析器，负责统一封装后端选择与错误提示。
#[derive(Debug, Default, Clone, Copy)]
pub struct BackendResolver;

impl BackendResolver {
    /// 根据配置和可用性探测结果解析最终后端。
    ///
    /// # 参数
    /// - `settings`：播放器配置
    /// - `availability`：当前环境中的后端可用性
    ///
    /// # 返回值
    /// - `MeloResult<ResolvedBackendChoice>`：解析后的后端选择和提示信息
    pub fn resolve_choice(
        &self,
        settings: &PlayerSettings,
        availability: BackendAvailability,
    ) -> MeloResult<ResolvedBackendChoice> {
        match settings.backend.as_str() {
            "mpv" | "mpv_ipc" | "mpv_lib" => Err(MeloError::Message(
                "mpv_backend_removed_use_native_or_auto".to_string(),
            )),
            "rodio" | "native" | "auto" | "" => {
                if availability.rodio {
                    Ok(ResolvedBackendChoice {
                        choice: BackendChoice::Rodio,
                        notice: None,
                    })
                } else {
                    Err(MeloError::Message("no_backend_available".to_string()))
                }
            }
            _ => {
                if availability.rodio {
                    Ok(ResolvedBackendChoice {
                        choice: BackendChoice::Rodio,
                        notice: None,
                    })
                } else {
                    Err(MeloError::Message("no_backend_available".to_string()))
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
