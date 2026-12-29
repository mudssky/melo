use thiserror::Error;

/// `rquickjs` 沙盒插件子系统错误类型。
///
/// 所有插件执行错误均在宿主机侧捕获，不得向 daemon 主循环 panic。
#[derive(Debug, Error)]
pub enum PluginError {
    /// 全局插件执行或下载槽位已耗尽，调用方可以稍后重试。
    #[error("plugin runtime busy")]
    Busy,
    /// 清单解析或字段校验失败。
    #[error("plugin manifest error: {0}")]
    Manifest(String),
    /// 插件文件或缓存读写失败。
    #[error("plugin io error: {0}")]
    Io(String),
    /// JS 脚本加载或语法/初始化失败。
    #[error("plugin script error: {0}")]
    Script(String),
    /// 插件调用触发异常、内存超限或栈溢出。
    #[error("plugin execution error: {0}")]
    Execution(String),
    /// 插件调用超过配置的超时时间被强制中断。
    #[error("plugin timeout after {0}ms")]
    Timeout(u64),
    /// 插件请求了未声明或被宿主机策略禁止的权限/域名。
    #[error("plugin permission denied: {0}")]
    Permission(String),
    /// 插件未导出目标扩展点方法，或清单未声明对应能力。
    #[error("plugin missing capability or hook: {0}")]
    MissingCapability(String),
    /// 插件返回值不符合约定的 JSON 契约。
    #[error("plugin contract error: {0}")]
    Contract(String),
    /// 宿主机受控 HTTP 桥接请求失败。
    #[error("plugin http error: {0}")]
    Http(String),
    /// 指定的插件 ID 未加载。
    #[error("plugin not found: {0}")]
    NotFound(String),
}

/// 插件子系统统一结果别名。
pub type PluginResult<T> = Result<T, PluginError>;

impl From<std::io::Error> for PluginError {
    /// 将标准 IO 错误映射为插件 IO 错误。
    ///
    /// # 参数
    /// - `err`：底层 IO 错误
    ///
    /// # 返回值
    /// - `PluginError`：包装后的插件 IO 错误
    fn from(err: std::io::Error) -> Self {
        Self::Io(err.to_string())
    }
}

impl From<serde_json::Error> for PluginError {
    /// 将 JSON 序列化/反序列化错误映射为契约错误。
    ///
    /// # 参数
    /// - `err`：JSON 解析错误
    ///
    /// # 返回值
    /// - `PluginError`：包装后的契约错误
    fn from(err: serde_json::Error) -> Self {
        Self::Contract(err.to_string())
    }
}
