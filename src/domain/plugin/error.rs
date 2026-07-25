use thiserror::Error;

/// 插件子系统错误。
///
/// 所有错误都应当在宿主侧捕获，不得向上 panic。
#[derive(Debug, Error)]
pub enum PluginError {
    /// 清单或配置解析失败。
    #[error("plugin manifest error: {0}")]
    Manifest(String),
    /// 读取插件文件失败。
    #[error("plugin io error: {0}")]
    Io(String),
    /// Wasm 编译/实例化失败。
    #[error("plugin compile error: {0}")]
    Compile(String),
    /// Hook 调用 trap 或业务失败（含 fuel/内存耗尽）。
    #[error("plugin trap: {0}")]
    Trap(String),
    /// 插件声明了当前宿主不支持的权限。
    #[error("plugin permission denied: {0}")]
    Permission(String),
    /// 插件未导出期望的 hook。
    #[error("plugin missing hook: {0}")]
    MissingHook(String),
    /// ABI/JSON 协议不兼容。
    #[error("plugin abi error: {0}")]
    Abi(String),
}

/// 插件子系统 Result 别名。
pub type PluginResult<T> = Result<T, PluginError>;

impl From<std::io::Error> for PluginError {
    /// 将 IO 错误映射为插件 IO 错误。
    ///
    /// # 参数
    /// - `err`：底层 IO 错误
    ///
    /// # 返回值
    /// - `PluginError`：插件层错误
    fn from(err: std::io::Error) -> Self {
        Self::Io(err.to_string())
    }
}

impl From<toml::de::Error> for PluginError {
    /// 将 TOML 解析错误映射为清单错误。
    ///
    /// # 参数
    /// - `err`：TOML 反序列化错误
    ///
    /// # 返回值
    /// - `PluginError`：插件层错误
    fn from(err: toml::de::Error) -> Self {
        Self::Manifest(err.to_string())
    }
}
