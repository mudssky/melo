//! Wasm 沙箱插件宿主：清单加载、受限执行、hook 调度。
//!
//! 设计目标：
//! - 插件以 `plugin.toml` + wasm/wat 形态分发
//! - 默认无 WASI（禁网、禁文件系统）
//! - 通过 fuel / 内存上限隔离失控插件
//! - 单插件 trap 不影响 daemon 进程

pub mod error;
pub mod hooks;
pub mod host;
pub mod manifest;
pub mod registry;

pub use error::{PluginError, PluginResult};
pub use hooks::{
    HookKind, ImportHookInput, MetadataHookInput, MetadataHookOutput, OrganizeMatchInput,
    OrganizeMatchOutput, SmartQueryInput, SmartQueryOutput,
};
pub use manifest::{PluginManifest, PluginPermissions};
pub use registry::{PluginLoadReport, PluginRegistry, ResourceBudget};

#[cfg(test)]
mod tests;
