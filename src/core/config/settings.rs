use std::collections::BTreeMap;
use std::path::PathBuf;

use camino::Utf8PathBuf;
use figment::Figment;
use figment::providers::{Env, Format, Serialized, Toml};
use serde::{Deserialize, Serialize};

use crate::core::config::paths;
use crate::core::error::{MeloError, MeloResult};
use crate::core::model::playback_mode::PlaybackMode;

/// 数据库相关配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DatabaseSettings {
    /// SQLite 数据库文件路径。
    pub path: Utf8PathBuf,
}

impl Default for DatabaseSettings {
    fn default() -> Self {
        Self {
            path: Utf8PathBuf::from_path_buf(paths::default_database_path())
                .expect("默认数据库路径必须是 UTF-8"),
        }
    }
}

/// Daemon 文档可见性模式。
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum DaemonDocsMode {
    Disabled,
    #[default]
    Local,
    Network,
}

impl DaemonDocsMode {
    /// 返回 docs 模式的稳定字符串表示。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `&'static str`：模式文本
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::Local => "local",
            Self::Network => "network",
        }
    }
}

/// Daemon 相关配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DaemonSettings {
    /// Daemon 绑定主机。
    pub host: String,
    /// 首选基础端口。
    pub base_port: u16,
    /// 高位端口自动避让次数。
    pub port_search_limit: u16,
    /// docs 对外可见性策略。
    pub docs: DaemonDocsMode,
    /// 显式 CORS 允许的 Origin 列表（含 scheme/host/port）。
    pub cors_origins: Vec<String>,
    /// 可选外部 Web UI 静态目录覆盖（留空时自动探测 `<data_dir>/web-dist` 并与编译期内嵌产物按时间择新）。
    pub web_dist_dir: Option<Utf8PathBuf>,
}

impl Default for DaemonSettings {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".to_string(),
            base_port: 38123,
            port_search_limit: 32,
            docs: DaemonDocsMode::Local,
            cors_origins: Vec::new(),
            web_dist_dir: None,
        }
    }
}

/// 个人单机/远控 API 鉴权配置（单一 Bearer Token）。
///
/// - 本机 loopback 监听默认免登；非 loopback 监听要求 `enabled = true` 且 `token` 非空
/// - `MELO_API_TOKEN` 非空时覆盖 `token` 并强制 `enabled = true`
#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct AuthSettings {
    /// 是否启用 HTTP/WS 鉴权。
    pub enabled: bool,
    /// 个人静态 Bearer Token；禁止写入日志或错误响应。
    pub token: String,
}

impl std::fmt::Debug for AuthSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuthSettings")
            .field("enabled", &self.enabled)
            .field("token", &if self.token.is_empty() { "" } else { "***" })
            .finish()
    }
}

/// 日志等级配置。
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum LoggingLevel {
    Error,
    #[default]
    Warning,
    Info,
    Debug,
    Trace,
}

impl LoggingLevel {
    /// 返回日志等级的稳定字符串表示。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `&'static str`：日志等级文本
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Info => "info",
            Self::Debug => "debug",
            Self::Trace => "trace",
        }
    }

    /// 返回两个日志等级中更详细的那个。
    ///
    /// # 参数
    /// - `other`：另一个待比较的日志等级
    ///
    /// # 返回值
    /// - `LoggingLevel`：更详细的日志等级
    pub fn max(self, other: Self) -> Self {
        if self.rank() >= other.rank() {
            self
        } else {
            other
        }
    }

    /// 返回日志等级的比较权重。
    fn rank(self) -> u8 {
        match self {
            Self::Error => 1,
            Self::Warning => 2,
            Self::Info => 3,
            Self::Debug => 4,
            Self::Trace => 5,
        }
    }
}

impl std::str::FromStr for LoggingLevel {
    type Err = ();

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "error" => Ok(Self::Error),
            "warning" => Ok(Self::Warning),
            "info" => Ok(Self::Info),
            "debug" => Ok(Self::Debug),
            "trace" => Ok(Self::Trace),
            _ => Err(()),
        }
    }
}

/// 日志输出格式。
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum LoggingFormat {
    #[default]
    Pretty,
    Json,
}

impl LoggingFormat {
    /// 返回日志格式的稳定字符串表示。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `&'static str`：日志格式文本
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pretty => "pretty",
            Self::Json => "json",
        }
    }
}

/// 单组件日志配置。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct LoggingComponentSettings {
    /// 组件级日志等级覆盖。
    pub level: Option<LoggingLevel>,
    /// 是否启用文件日志。
    pub file_enabled: bool,
    /// 文件日志路径。
    pub file_path: Option<String>,
    /// 是否启用终端前缀。
    pub prefix_enabled: Option<bool>,
}

/// Daemon 组件日志配置。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct DaemonLoggingSettings {
    /// 组件级日志等级覆盖。
    pub level: Option<LoggingLevel>,
    /// 是否启用文件日志。
    pub file_enabled: bool,
    /// 文件日志路径。
    pub file_path: Option<String>,
    /// 是否启用终端前缀。
    pub prefix_enabled: Option<bool>,
    /// 是否允许运行时临时提升级别。
    pub allow_runtime_level_override: bool,
}

impl Default for DaemonLoggingSettings {
    fn default() -> Self {
        Self {
            level: None,
            file_enabled: true,
            file_path: None,
            prefix_enabled: None,
            allow_runtime_level_override: true,
        }
    }
}

/// 日志总配置。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct LoggingSettings {
    /// 全局默认日志等级。
    pub level: LoggingLevel,
    /// 终端输出格式。
    pub terminal_format: LoggingFormat,
    /// 文件输出格式。
    pub file_format: LoggingFormat,
    /// 是否默认启用前缀。
    pub prefix_enabled: bool,
    /// CLI 前缀文本。
    pub cli_prefix: String,
    /// Daemon 前缀文本。
    pub daemon_prefix: String,
    /// CLI 日志配置。
    pub cli: LoggingComponentSettings,
    /// Daemon 日志配置。
    pub daemon: DaemonLoggingSettings,
}

impl Default for LoggingSettings {
    fn default() -> Self {
        Self {
            level: LoggingLevel::Warning,
            terminal_format: LoggingFormat::Pretty,
            file_format: LoggingFormat::Json,
            prefix_enabled: true,
            cli_prefix: "cli".to_string(),
            daemon_prefix: "daemon".to_string(),
            cli: LoggingComponentSettings::default(),
            daemon: DaemonLoggingSettings::default(),
        }
    }
}

/// 播放器相关配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PlayerSettings {
    /// 播放后端选择（`auto` / `native`）。
    pub backend: String,
    /// 默认音量（0-100）。
    pub volume: u8,
    /// 默认播放模式。
    pub default_mode: PlaybackMode,
    /// 是否开启独占 / Bit-Perfect 输出模式。
    pub exclusive_mode: bool,
    /// 可选输出设备名称/ID；空表示系统默认设备。
    pub output_device: Option<String>,
    /// 是否恢复上一次 daemon 会话。
    pub restore_last_session: bool,
    /// 恢复后是否自动继续播放。
    pub resume_after_restore: bool,
    /// 服务器出声控制权租约秒数；`0` 表示禁用互斥锁。
    pub output_lock_ttl_secs: u64,
    /// 是否允许 `steal` 强制接管出声控制权。
    pub output_allow_steal: bool,
}

impl Default for PlayerSettings {
    fn default() -> Self {
        Self {
            backend: "auto".to_string(),
            volume: 100,
            default_mode: PlaybackMode::Ordered,
            exclusive_mode: false,
            output_device: None,
            restore_last_session: true,
            resume_after_restore: false,
            output_lock_ttl_secs: 30,
            output_allow_steal: true,
        }
    }
}

/// CLI 相关配置。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CliSettings {
    /// 帮助文案 locale 覆盖（如 `zh-CN` / `en` / `ja`）；空则跟随环境变量。
    pub locale: Option<String>,
}

/// TUI 相关配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TuiSettings {
    /// 是否显示底部帮助提示。
    pub show_footer_hints: bool,
}

impl Default for TuiSettings {
    fn default() -> Self {
        Self {
            show_footer_hints: true,
        }
    }
}

/// 直接打开相关配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OpenSettings {
    /// 裸 `melo` 是否扫描当前目录。
    pub scan_current_dir: bool,
    /// 目录递归扫描深度。
    pub max_depth: usize,
    /// 进入前台前同步预热的曲目数量。
    pub prewarm_limit: usize,
    /// 后台任务并发度。
    pub background_jobs: usize,
}

impl Default for OpenSettings {
    fn default() -> Self {
        Self {
            scan_current_dir: true,
            max_depth: 2,
            prewarm_limit: 20,
            background_jobs: 4,
        }
    }
}

/// Smart playlist 配置项。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SmartPlaylistDefinition {
    /// 查询字符串。
    pub query: String,
    /// 可选描述。
    pub description: Option<String>,
}

/// 临时歌单可见性配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EphemeralVisibilitySettings {
    /// 文件路径临时歌单是否可见。
    pub path_file: bool,
    /// 目录路径临时歌单是否可见。
    pub path_dir: bool,
    /// 当前目录临时歌单是否可见。
    pub cwd_dir: bool,
}

impl Default for EphemeralVisibilitySettings {
    fn default() -> Self {
        Self {
            path_file: false,
            path_dir: true,
            cwd_dir: true,
        }
    }
}

/// 临时歌单配置。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EphemeralPlaylistSettings {
    /// 默认过期时间，单位为秒。
    pub default_ttl_seconds: u64,
    /// 来源类型对应的可见性策略。
    pub visibility: EphemeralVisibilitySettings,
}

/// 播放列表配置。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PlaylistSettings {
    /// 智能歌单集合。
    pub smart: BTreeMap<String, SmartPlaylistDefinition>,
    /// 临时歌单配置。
    pub ephemeral: EphemeralPlaylistSettings,
}

/// 封面缓存体积与路径策略。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CoverSettings {
    /// 可选覆盖缓存目录；相对路径相对配置文件目录解析。
    pub path: Option<Utf8PathBuf>,
    /// 缓存总字节上限（默认 512 MiB）。
    pub max_bytes: u64,
}

impl Default for CoverSettings {
    fn default() -> Self {
        Self {
            path: None,
            max_bytes: 512 * 1024 * 1024,
        }
    }
}

/// 统一非音轨真源资产 Blob 存储配置（基于 Apache OpenDAL，默认本地 `services-fs`，永不 LRU 淘汰）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BlobStorageSettings {
    /// 存储后端类型（默认 `fs`；未来按需通过 Cargo feature 扩展 `s3` 等远端后端）。
    pub backend: String,
    /// 可选自定义 Blob 根目录；留空时默认位于数据库同级 `blobs/` 目录。
    pub path: Option<Utf8PathBuf>,
}

impl Default for BlobStorageSettings {
    fn default() -> Self {
        Self {
            backend: "fs".to_string(),
            path: None,
        }
    }
}

/// 配置文件中可选声明的初始曲库根目录（daemon 启动时幂等同步进 SQLite `library_roots` 表）。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct LibraryRootConfig {
    /// 曲库根目录绝对路径（如 `/mnt/data/MusicLibrary`）。
    pub path: String,
    /// 可选展示名称。
    pub name: Option<String>,
    /// 该根目录是否启用只读保护（禁止任何内嵌标签/封面/歌词写回）。
    pub read_only: bool,
}

/// 封面与歌词资源来源优先级策略。
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AssetSourcePriority {
    /// 默认优先读取旁置 Sidecar 文件，缺失时回退音频内嵌元数据。
    #[default]
    SidecarFirst,
    /// 优先读取音频内嵌元数据，缺失时回退旁置 Sidecar 文件。
    EmbeddedFirst,
}

impl AssetSourcePriority {
    /// 返回资源来源优先级的稳定字符串表示。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `&'static str`：`sidecar_first` 或 `embedded_first`
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SidecarFirst => "sidecar_first",
            Self::EmbeddedFirst => "embedded_first",
        }
    }

    /// 从字符串解析资源来源优先级。
    ///
    /// # 参数
    /// - `raw`：原始策略字符串
    ///
    /// # 返回值
    /// - `Option<Self>`：解析成功时返回对应枚举
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "sidecar_first" => Some(Self::SidecarFirst),
            "embedded_first" => Some(Self::EmbeddedFirst),
            _ => None,
        }
    }
}

/// 基础元数据（标题/艺人/专辑/流派等）默认保存策略。
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum MetadataSaveStrategy {
    /// 快速本地覆盖层（默认）：毫秒级写入 SQLite，不修改原音频文件，增量/全量扫描自动保留，并支持按需批量原子写回。
    #[default]
    Overlay,
    /// 直接原子写回音频本体（可写曲库下直接写回，只读曲库下自动安全回落至本地覆盖层）。
    Embedded,
}

impl MetadataSaveStrategy {
    /// 返回基础元数据保存策略的稳定字符串表示。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `&'static str`：`overlay` 或 `embedded`
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Overlay => "overlay",
            Self::Embedded => "embedded",
        }
    }

    /// 从字符串解析基础元数据保存策略。
    ///
    /// # 参数
    /// - `raw`：策略字符串
    ///
    /// # 返回值
    /// - `Option<Self>`：解析成功时返回对应枚举
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "overlay" => Some(Self::Overlay),
            "embedded" => Some(Self::Embedded),
            _ => None,
        }
    }
}

/// 封面或歌词的独立默认保存策略。
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AssetSaveStrategy {
    /// 旁置 Sidecar 文件（默认）：高性能不碰原音频，只读曲库自动回落至本地覆盖层。
    #[default]
    Sidecar,
    /// 直接原子写回音频本体（受只读保护校验）。
    Embedded,
    /// 智能跟随当前来源：原为内嵌则写内嵌，原为外置则写外置，为空时回落旁置 Sidecar（只读曲库安全回落本地覆盖层）。
    Follow,
}

impl AssetSaveStrategy {
    /// 返回资产保存策略的稳定字符串表示。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `&'static str`：`sidecar` / `embedded` / `follow`
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sidecar => "sidecar",
            Self::Embedded => "embedded",
            Self::Follow => "follow",
        }
    }

    /// 从字符串解析资产保存策略。
    ///
    /// # 参数
    /// - `raw`：策略字符串
    ///
    /// # 返回值
    /// - `Option<Self>`：解析成功时返回对应枚举
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "sidecar" => Some(Self::Sidecar),
            "embedded" => Some(Self::Embedded),
            "follow" => Some(Self::Follow),
            _ => None,
        }
    }
}

/// 媒体库配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LibrarySettings {
    /// 全局只读保护开关：开启时禁止任何音频文件内嵌标签/封面/歌词写回。
    pub read_only: bool,
    /// 封面与歌词的读取优先级（默认 `sidecar_first`，可按需切为 `embedded_first`）。
    pub sidecar_priority: AssetSourcePriority,
    /// 基础元数据默认保存策略（默认 `overlay`，可配为 `embedded`）。
    pub metadata_save_strategy: MetadataSaveStrategy,
    /// 封面默认保存策略（默认 `sidecar`，可配为 `embedded` 或 `follow`）。
    pub cover_save_strategy: AssetSaveStrategy,
    /// 歌词默认保存策略（默认 `sidecar`，可配为 `embedded` 或 `follow`）。
    pub lyrics_save_strategy: AssetSaveStrategy,
    /// 声明式初始曲库根目录列表；daemon 启动时会与 SQLite `library_roots` 合并同步。
    pub roots: Vec<LibraryRootConfig>,
    /// daemon 启动后是否自动触发一次后台增量扫描。
    pub scan_on_startup: bool,
    /// 定时后台增量扫描间隔（分钟）；`0` 表示禁用定时扫描。
    pub scan_interval_minutes: u64,
    /// 扫描时并行读取音频标签的工作并发度（1..=16，默认 4）。
    pub scan_concurrency: usize,
    /// Web 端服务端目录浏览器（`/api/system/fs/browse`）允许浏览的根路径白名单；留空表示允许系统根目录浏览。
    pub browse_allowed_roots: Vec<String>,
    /// 歌词与在线抓取配置。
    pub lyrics: LibraryLyricsSettings,
    /// 封面 BLOB 缓存配置。
    pub covers: CoverSettings,
    /// 非音轨真源资产（歌单封面、只读覆盖层封面/歌词、自定义字体）Blob 存储配置。
    pub blobs: BlobStorageSettings,
}

impl Default for LibrarySettings {
    fn default() -> Self {
        Self {
            read_only: false,
            sidecar_priority: AssetSourcePriority::SidecarFirst,
            metadata_save_strategy: MetadataSaveStrategy::Overlay,
            cover_save_strategy: AssetSaveStrategy::Sidecar,
            lyrics_save_strategy: AssetSaveStrategy::Sidecar,
            roots: Vec::new(),
            scan_on_startup: false,
            scan_interval_minutes: 0,
            scan_concurrency: 4,
            browse_allowed_roots: Vec::new(),
            lyrics: LibraryLyricsSettings::default(),
            covers: CoverSettings::default(),
            blobs: BlobStorageSettings::default(),
        }
    }
}

/// 插件系统配置（基于嵌入式 `rquickjs` 沙盒）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PluginSettings {
    /// 是否启用插件加载。
    pub enabled: bool,
    /// 插件目录列表（每个子目录为独立插件：`manifest.json + index.js`）。
    pub dirs: Vec<String>,
    /// 插件 JS 堆内存上限（字节，默认 16 MiB）。
    pub max_memory_bytes: usize,
    /// 插件 JS 调用栈上限（字节，默认 512 KiB）。
    pub max_stack_bytes: usize,
    /// 单次插件调用超时（毫秒，默认 10s）。
    pub timeout_ms: u64,
    /// 在线音源边播边缓存目录（相对路径基于数据库所在目录解析）。
    pub stream_cache_dir: String,
    /// 一键收入本地曲库的默认目标目录（留空则使用数据库目录下的 `downloads`）。
    pub import_target_dir: Option<String>,
    /// 是否允许插件请求在 DNS 解析到 `198.18.0.0/15`（常见 Clash/Mihomo/Sing-box TUN Fake-IP）时放行；默认 `false` 保持严格 SSRF 防护。
    pub allow_fake_ip_proxy: bool,
    /// 可选显式代理地址（如 `http://127.0.0.1:7890`）；留空时默认直连且禁用环境变量代理。
    pub proxy_url: Option<String>,
}

impl Default for PluginSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            dirs: vec!["plugins".to_string()],
            max_memory_bytes: 16 * 1024 * 1024,
            max_stack_bytes: 512 * 1024,
            timeout_ms: 10_000,
            stream_cache_dir: "cache/streams".to_string(),
            import_target_dir: None,
            allow_fake_ip_proxy: false,
            proxy_url: None,
        }
    }
}

/// 歌词子系统配置。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LibraryLyricsSettings {
    /// 是否允许在线抓取歌词（总开关，默认关闭）。
    pub online_enabled: bool,
    /// 是否记录 provider 调用日志。
    pub log_provider_calls: bool,
    /// 各 provider 细项配置。
    pub providers: LibraryLyricsProvidersSettings,
}

/// 在线歌词 provider 集合配置。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LibraryLyricsProvidersSettings {
    /// lrclib.net provider。
    pub lrclib: LrclibProviderSettings,
}

/// lrclib provider 配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LrclibProviderSettings {
    /// 是否启用该 provider（默认关闭）。
    pub enabled: bool,
    /// API 根地址。
    pub base_url: String,
    /// 请求超时毫秒。
    pub timeout_ms: u64,
}

impl Default for LrclibProviderSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            base_url: "https://lrclib.net".to_string(),
            timeout_ms: 5_000,
        }
    }
}

/// 流媒体按需转码与磁盘缓存配置（可选外部 `ffmpeg`，未检测到时自动降级为原文件直出）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StreamSettings {
    /// 是否启用按需音频转码（默认 true；未检测到 `ffmpeg` 时自动降级原文件直出）。
    pub transcode_enabled: bool,
    /// 可选 `ffmpeg` 可执行文件路径覆盖；留空时自动从系统 `PATH` 探测 `ffmpeg`。
    pub ffmpeg_path: Option<Utf8PathBuf>,
    /// 转码产物磁盘缓存目录（相对路径以配置目录 / `MELO_DATA_DIR` 为基准解析）。
    pub transcode_cache_dir: Utf8PathBuf,
    /// 转码缓存目录总字节上限（默认 2 GiB，超限时按 LRU 淘汰最久未命中的缓存）。
    pub transcode_cache_max_bytes: u64,
    /// 全局并发转码路数上限（默认 2，运行时限制在 1..=16）。
    pub transcode_max_concurrency: usize,
    /// 单曲转码超时秒数（默认 180 秒，运行时限制在 10..=1800）。
    pub transcode_timeout_secs: u64,
}

impl Default for StreamSettings {
    fn default() -> Self {
        Self {
            transcode_enabled: true,
            ffmpeg_path: None,
            transcode_cache_dir: Utf8PathBuf::from("cache/transcode"),
            transcode_cache_max_bytes: 2 * 1024 * 1024 * 1024,
            transcode_max_concurrency: 2,
            transcode_timeout_secs: 180,
        }
    }
}

impl StreamSettings {
    /// 解析转码磁盘缓存的绝对目录路径。
    ///
    /// # 参数
    /// - `base_dir`：配置/数据基准目录
    ///
    /// # 返回值
    /// - `PathBuf`：转码缓存绝对路径
    pub fn resolve_cache_dir(&self, base_dir: &std::path::Path) -> PathBuf {
        let raw = self.transcode_cache_dir.as_std_path();
        if raw.is_absolute() {
            raw.to_path_buf()
        } else {
            base_dir.join(raw)
        }
    }
}

/// 内置 Streamable HTTP MCP 服务端配置。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct McpSettings {
    /// 是否在 `melo daemon` 上挂载原生 Streamable HTTP `/mcp` 端点（默认 true）。
    ///
    /// 复用 daemon 既有的 `auth_middleware`（Bearer Token）与 `origin_guard`；不需要时可关闭。
    pub http_enabled: bool,
}

impl Default for McpSettings {
    fn default() -> Self {
        Self { http_enabled: true }
    }
}

/// Melo 的全局配置。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// 数据库配置。
    pub database: DatabaseSettings,
    /// Daemon 配置。
    pub daemon: DaemonSettings,
    /// API 鉴权配置。
    pub auth: AuthSettings,
    /// 内置 HTTP MCP 端点配置。
    pub mcp: McpSettings,
    /// 日志配置。
    pub logging: LoggingSettings,
    /// 播放器配置。
    pub player: PlayerSettings,
    /// 流媒体按需转码与缓存配置。
    pub stream: StreamSettings,
    /// 直接打开配置。
    pub open: OpenSettings,
    /// 媒体库配置。
    pub library: LibrarySettings,
    /// 播放列表配置。
    pub playlists: PlaylistSettings,
    /// CLI 配置。
    pub cli: CliSettings,
    /// TUI 配置。
    pub tui: TuiSettings,
    /// 插件配置。
    pub plugins: PluginSettings,
    /// 运行时配置来源元信息（不参与 TOML 反序列化，用于 `/api/system/config`、Web 与 CLI 透明展示）。
    #[serde(skip)]
    pub runtime_meta: SettingsRuntimeMeta,
}

/// 进程加载 `Settings` 时记录的路径与来源元信息。
#[derive(Debug, Clone, Default)]
pub struct SettingsRuntimeMeta {
    /// 实际解析到的配置文件路径。
    pub config_path: PathBuf,
    /// 配置文件路径命中的来源优先级。
    pub config_source: paths::ConfigLocationSource,
    /// 加载时刻配置文件是否存在于磁盘。
    pub config_exists: bool,
    /// 显式设置的 `MELO_DATA_DIR`（若存在）。
    pub env_data_dir: Option<PathBuf>,
}

impl Settings {
    /// 从配置文件加载设置，未提供时回退到默认值。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<Self>`：解析后的配置
    pub fn load() -> MeloResult<Self> {
        let resolved = paths::resolve_config_location();
        Self::load_from_location(resolved)
    }

    /// 通过 `Figment` 按「默认值 < TOML 文件 < `MELO_*__*` 环境变量 < 专用快捷环境变量」分层加载配置。
    ///
    /// # 参数
    /// - `path`：TOML 配置文件路径（文件不存在时自动使用默认值）
    ///
    /// # 返回值
    /// - `MeloResult<Self>`：解析后的强类型配置
    pub fn load_from_path(path: impl AsRef<std::path::Path>) -> MeloResult<Self> {
        let path_buf = path.as_ref().to_path_buf();
        let exists = path_buf.is_file();
        Self::load_from_location(paths::ResolvedConfigLocation {
            path: path_buf,
            source: paths::ConfigLocationSource::ExplicitPath,
            exists,
        })
    }

    /// 基于已解析的配置定位对象执行分层加载并填充 `runtime_meta`。
    fn load_from_location(location: paths::ResolvedConfigLocation) -> MeloResult<Self> {
        let config_path = location.path.clone();
        let mut defaults = Self::default();
        // 相对配置文件目录的默认数据库名，保持与历史 `melo.db` 锚点语义一致。
        defaults.database.path = Utf8PathBuf::from("melo.db");

        // 仅接管包含双下划线的分层环境变量（MELO_<SECTION>__<KEY>），避免与 MELO_CONFIG_PATH 等平铺变量冲突。
        let env_provider = Env::prefixed("MELO_")
            .filter(|key| key.as_str().contains("__"))
            .split("__");

        let mut settings: Self = Figment::from(Serialized::defaults(defaults))
            .merge(Toml::file(&config_path))
            .merge(env_provider)
            .extract()
            .map_err(|err| MeloError::Message(err.to_string()))?;

        if let Some(path) = &settings.library.covers.path {
            let absolute = paths::resolve_from_config_dir(&config_path, path.as_std_path());
            settings.library.covers.path = Some(
                Utf8PathBuf::from_path_buf(absolute)
                    .map_err(|_| MeloError::Message("cover path must be utf-8".into()))?,
            );
        }
        if let Some(path) = &settings.library.blobs.path {
            let absolute = paths::resolve_from_config_dir(&config_path, path.as_std_path());
            settings.library.blobs.path = Some(
                Utf8PathBuf::from_path_buf(absolute)
                    .map_err(|_| MeloError::Message("blob path must be utf-8".into()))?,
            );
        }
        if let Some(path) = &settings.stream.ffmpeg_path {
            let raw = path.as_str().trim();
            if raw.is_empty() {
                settings.stream.ffmpeg_path = None;
            } else if raw.contains('/') || raw.contains('\\') {
                let absolute =
                    paths::resolve_from_config_dir(&config_path, std::path::Path::new(raw));
                settings.stream.ffmpeg_path = Some(
                    Utf8PathBuf::from_path_buf(absolute)
                        .map_err(|_| MeloError::Message("ffmpeg path must be utf-8".into()))?,
                );
            }
        }
        let resolved_db = std::env::var("MELO_DB_PATH")
            .map(PathBuf::from)
            .unwrap_or_else(|_| {
                paths::resolve_from_config_dir(&config_path, settings.database.path.as_std_path())
            });
        settings.database.path = Utf8PathBuf::from_path_buf(resolved_db)
            .map_err(|_| MeloError::Message("database path must be utf-8".to_string()))?;

        // 部署注入密钥时自动启用鉴权，避免仅覆盖 token 却忘了开 enabled。
        if let Ok(token) = std::env::var("MELO_API_TOKEN") {
            let token = token.trim();
            if !token.is_empty() {
                settings.auth.token = token.to_string();
                settings.auth.enabled = true;
            }
        }

        settings.runtime_meta = SettingsRuntimeMeta {
            config_path: location.path,
            config_source: location.source,
            config_exists: location.exists,
            env_data_dir: paths::explicit_data_dir(),
        };

        Ok(settings)
    }

    /// 返回用于解析相对路径（如插件目录、流缓存、下载目录）的基准目录。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `std::path::PathBuf`：数据库文件所在父目录（若无父目录则回退当前工作目录）
    pub fn config_base_dir(&self) -> std::path::PathBuf {
        self.database
            .path
            .as_std_path()
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(std::path::Path::to_path_buf)
            .unwrap_or_else(|| {
                std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."))
            })
    }

    /// 为测试构造一个只指定数据库路径的配置。
    ///
    /// # 参数
    /// - `path`：测试数据库路径
    ///
    /// # 返回值
    /// - `Self`：测试用配置
    pub fn for_test(path: std::path::PathBuf) -> Self {
        let config_path = path
            .parent()
            .unwrap_or_else(|| std::path::Path::new("."))
            .join("config.toml");
        let config_exists = config_path.is_file();
        Self {
            database: DatabaseSettings {
                path: Utf8PathBuf::from_path_buf(path).expect("测试数据库路径必须是 UTF-8"),
            },
            runtime_meta: SettingsRuntimeMeta {
                config_path,
                config_source: paths::ConfigLocationSource::ExplicitPath,
                config_exists,
                env_data_dir: None,
            },
            ..Self::default()
        }
    }
}
