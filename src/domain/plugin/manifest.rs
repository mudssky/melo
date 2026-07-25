use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::error::{PluginError, PluginResult};
use super::hooks::HookKind;

/// 插件权限声明。默认全部关闭（禁网、无宿主额外能力）。
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct PluginPermissions {
    /// 是否允许访问网络。当前宿主不支持，声明为 true 将拒绝加载。
    pub network: bool,
}

/// `plugin.toml` 清单。
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct PluginManifest {
    /// 插件唯一名称。
    pub name: String,
    /// 语义化版本字符串。
    #[serde(default = "default_version")]
    pub version: String,
    /// 可选描述。
    #[serde(default)]
    pub description: String,
    /// 入口 wasm/wat 文件（相对清单目录）。
    pub entry: String,
    /// 声明导出的 hook 列表。
    #[serde(default)]
    pub hooks: Vec<String>,
    /// 权限声明。
    #[serde(default)]
    pub permissions: PluginPermissions,
}

/// 默认版本号。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `String`：默认 `0.1.0`
fn default_version() -> String {
    "0.1.0".to_string()
}

impl PluginManifest {
    /// 从 `plugin.toml` 路径加载清单。
    ///
    /// # 参数
    /// - `path`：清单文件路径
    ///
    /// # 返回值
    /// - `PluginResult<Self>`：解析后的清单
    pub fn load_from_path(path: impl AsRef<Path>) -> PluginResult<Self> {
        let text = std::fs::read_to_string(path.as_ref())?;
        Self::parse(&text)
    }

    /// 解析清单文本。
    ///
    /// # 参数
    /// - `text`：TOML 文本
    ///
    /// # 返回值
    /// - `PluginResult<Self>`：解析后的清单
    pub fn parse(text: &str) -> PluginResult<Self> {
        let manifest: Self = toml::from_str(text)?;
        if manifest.name.trim().is_empty() {
            return Err(PluginError::Manifest("name is required".into()));
        }
        if manifest.entry.trim().is_empty() {
            return Err(PluginError::Manifest("entry is required".into()));
        }
        Ok(manifest)
    }

    /// 校验权限是否可被当前宿主接受。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `PluginResult<()>`：通过或拒绝原因
    pub fn validate_permissions(&self) -> PluginResult<()> {
        // 一期：不提供任何 WASI/网络能力；声明 network=true 直接拒绝。
        if self.permissions.network {
            return Err(PluginError::Permission(
                "network is not supported by the current Wasm host".into(),
            ));
        }
        Ok(())
    }

    /// 解析声明的 hook 枚举列表（忽略未知名称）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Vec<HookKind>`：已识别的 hook
    pub fn declared_hooks(&self) -> Vec<HookKind> {
        self.hooks
            .iter()
            .filter_map(|name| HookKind::parse(name))
            .collect()
    }

    /// 解析入口文件绝对路径。
    ///
    /// # 参数
    /// - `manifest_dir`：清单所在目录
    ///
    /// # 返回值
    /// - `PathBuf`：入口路径
    pub fn entry_path(&self, manifest_dir: &Path) -> PathBuf {
        manifest_dir.join(&self.entry)
    }
}
