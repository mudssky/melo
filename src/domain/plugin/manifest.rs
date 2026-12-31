use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::error::{PluginError, PluginResult};

/// 插件支持声明的 6 类核心扩展点能力。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PluginCapability {
    /// 音源搜索与播放流解析（`searchTracks` / `resolveStream`）。
    Source,
    /// 歌词搜索（`searchLyrics`）。
    Lyrics,
    /// 元数据与封面刮削（`scrapeMetadata`）。
    Metadata,
    /// 播放记录上报（`scrobble`）。
    Scrobbler,
    /// 外部歌单导入（`importPlaylist`）。
    PlaylistImport,
    /// 发现页榜单与推荐歌单浏览（`getTopLists` / `getTopListDetail` / `getRecommendSheetTags` / `getRecommendSheets` / `getSheetDetail`）。
    Discover,
}

impl PluginCapability {
    /// 返回能力对应的规范字符串标识。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `&'static str`：规范能力名
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::Lyrics => "lyrics",
            Self::Metadata => "metadata",
            Self::Scrobbler => "scrobbler",
            Self::PlaylistImport => "playlist_import",
            Self::Discover => "discover",
        }
    }
}

/// 插件权限声明（仅开放显式声明的 HTTP 域名白名单）。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(default, deny_unknown_fields)]
pub struct PluginPermissions {
    /// 允许通过宿主机 `melo.http.fetch` 访问的域名白名单（支持精确域名与 `*.example.com`）。
    pub domains: Vec<String>,
}

/// 插件宿主托管响应缓存 TTL 配置（秒；未填走宿主默认值，`0` 表示关闭对应缓存）。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(default, deny_unknown_fields)]
pub struct PluginCacheConfig {
    /// 发现页排行榜分组列表缓存时长（默认 1800 秒 / 30 分钟）。
    pub top_lists_ttl_seconds: Option<u64>,
    /// 发现页榜单/歌单详情曲目缓存时长（默认 900 秒 / 15 分钟）。
    pub detail_ttl_seconds: Option<u64>,
    /// 发现页推荐歌单分类标签缓存时长（默认 86400 秒 / 24 小时）。
    pub sheet_tags_ttl_seconds: Option<u64>,
    /// 发现页推荐歌单分页列表缓存时长（默认 900 秒 / 15 分钟）。
    pub sheets_ttl_seconds: Option<u64>,
}

/// 插件配置表单字段类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PluginConfigFieldType {
    /// 明文文本输入。
    Text,
    /// 敏感凭据（Cookie / API Key 等；API 返回时脱敏、日志自动打码）。
    Secret,
    /// 枚举下拉选择。
    Select,
    /// 布尔开关。
    Boolean,
}

/// `select` 类型配置项的单个候选项。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PluginConfigSelectOption {
    /// 实际保存并传给插件的枚举值。
    pub value: String,
    /// 展示给用户的可读标签。
    pub label: String,
}

/// 插件清单声明的单条配置表单字段。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PluginConfigField {
    /// 配置键名（须匹配 `[a-zA-Z0-9][a-zA-Z0-9_-]{0,63}`）。
    pub key: String,
    /// 面向用户的字段显示标签。
    pub label: String,
    /// 字段类型（`text` / `secret` / `select` / `boolean`）。
    #[serde(rename = "type")]
    pub field_type: PluginConfigFieldType,
    /// 是否必填。
    #[serde(default)]
    pub required: bool,
    /// 字段说明提示。
    #[serde(default)]
    pub description: String,
    /// 默认值（`boolean` 字段支持 `true`/`false`，其余字段为字符串）。
    #[serde(default)]
    pub default: Option<serde_json::Value>,
    /// 当 `type == "select"` 时的合法选项列表。
    #[serde(default)]
    pub options: Vec<PluginConfigSelectOption>,
}

/// 单目录插件包 `manifest.json` 清单。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PluginManifest {
    /// 插件唯一 ID（须匹配 `[a-z0-9][a-z0-9_-]{0,63}`）。
    pub id: String,
    /// 人类可读名称。
    pub name: String,
    /// 语义化版本号。
    #[serde(default = "default_version")]
    pub version: String,
    /// 可选功能简介。
    #[serde(default)]
    pub description: String,
    /// 可选作者信息。
    #[serde(default)]
    pub author: String,
    /// 可选插件主页 URL（供社区索引与插件详情展示）。
    #[serde(default)]
    pub homepage: Option<String>,
    /// 可选插件源码仓库 URL。
    #[serde(default)]
    pub repository: Option<String>,
    /// 可选声明要求的最低 Melo 版本号。
    #[serde(default)]
    pub min_melo_version: Option<String>,
    /// JS 入口文件名（相对插件目录，默认 `index.js`，严禁路径穿越）。
    #[serde(default = "default_entry")]
    pub entry: String,
    /// 声明提供的扩展点能力列表。
    #[serde(default)]
    pub capabilities: Vec<PluginCapability>,
    /// 权限声明。
    #[serde(default)]
    pub permissions: PluginPermissions,
    /// 可选声明式用户配置表单定义（宿主自动渲染并在 SQLite 中加密/脱敏管理）。
    #[serde(default)]
    pub config_schema: Vec<PluginConfigField>,
    /// 可选宿主托管缓存 TTL 配置（秒；未填走宿主默认值，`0` 表示关闭对应缓存）。
    #[serde(default)]
    pub cache: PluginCacheConfig,
}

/// 默认插件版本号。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `String`：默认 `"0.1.0"`
fn default_version() -> String {
    "0.1.0".to_string()
}

/// 默认入口脚本文件名。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `String`：默认 `"index.js"`
fn default_entry() -> String {
    "index.js".to_string()
}

impl PluginManifest {
    /// 从 `manifest.json` 文件加载并校验插件清单。
    ///
    /// # 参数
    /// - `path`：`manifest.json` 文件路径
    ///
    /// # 返回值
    /// - `PluginResult<Self>`：校验通过的清单结构
    pub fn load_from_path(path: impl AsRef<Path>) -> PluginResult<Self> {
        let text = std::fs::read_to_string(path.as_ref())?;
        Self::parse(&text)
    }

    /// 解析并校验 JSON 清单文本。
    ///
    /// # 参数
    /// - `text`：`manifest.json` 原文
    ///
    /// # 返回值
    /// - `PluginResult<Self>`：校验通过的清单结构
    pub fn parse(text: &str) -> PluginResult<Self> {
        let manifest: Self =
            serde_json::from_str(text).map_err(|err| PluginError::Manifest(err.to_string()))?;
        manifest.validate()?;
        Ok(manifest)
    }

    /// 校验插件 ID、入口路径安全边界与域名白名单格式。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `PluginResult<()>`：校验结果
    pub fn validate(&self) -> PluginResult<()> {
        validate_plugin_id(&self.id)?;
        if self.name.trim().is_empty() {
            return Err(PluginError::Manifest("name is required".to_string()));
        }
        validate_entry_path(&self.entry)?;
        for domain in &self.permissions.domains {
            validate_domain_pattern(domain)?;
        }
        validate_config_schema(&self.config_schema)?;
        Ok(())
    }

    /// 判断清单是否声明了指定扩展点能力。
    ///
    /// # 参数
    /// - `capability`：目标能力
    ///
    /// # 返回值
    /// - `bool`：声明返回 `true`
    pub fn has_capability(&self, capability: PluginCapability) -> bool {
        self.capabilities.contains(&capability)
    }

    /// 解析入口脚本在插件目录内的路径（已排除路径穿越）。
    ///
    /// # 参数
    /// - `plugin_dir`：插件根目录
    ///
    /// # 返回值
    /// - `PluginResult<PathBuf>`：入口脚本完整路径
    pub fn entry_path(&self, plugin_dir: &Path) -> PluginResult<PathBuf> {
        validate_entry_path(&self.entry)?;
        Ok(plugin_dir.join(&self.entry))
    }

    /// 判断给定主机名是否命中 `permissions.domains` 白名单。
    ///
    /// # 参数
    /// - `host`：待校验的目标主机名（不含端口）
    ///
    /// # 返回值
    /// - `bool`：命中白名单返回 `true`
    pub fn is_domain_allowed(&self, host: &str) -> bool {
        let normalized_host = host.trim().trim_end_matches('.').to_ascii_lowercase();
        if normalized_host.is_empty() {
            return false;
        }
        self.permissions
            .domains
            .iter()
            .any(|pattern| domain_pattern_matches(pattern, &normalized_host))
    }
}

/// 校验插件配置表单定义合法性（键名格式、无重名、`select` 含非空选项）。
///
/// # 参数
/// - `schema`：清单声明的配置字段列表
///
/// # 返回值
/// - `PluginResult<()>`：合法返回 `Ok(())`
fn validate_config_schema(schema: &[PluginConfigField]) -> PluginResult<()> {
    let mut seen = std::collections::HashSet::new();
    for field in schema {
        let bytes = field.key.as_bytes();
        if bytes.is_empty() || bytes.len() > 64 {
            return Err(PluginError::Manifest(format!(
                "config_schema key `{}` must be 1..=64 ASCII characters",
                field.key
            )));
        }
        if !bytes[0].is_ascii_alphanumeric()
            || !bytes
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || *b == b'-' || *b == b'_')
        {
            return Err(PluginError::Manifest(format!(
                "config_schema key `{}` may only contain [a-zA-Z0-9_-]",
                field.key
            )));
        }
        if !seen.insert(field.key.as_str()) {
            return Err(PluginError::Manifest(format!(
                "duplicate config_schema key `{}`",
                field.key
            )));
        }
        if field.label.trim().is_empty() {
            return Err(PluginError::Manifest(format!(
                "config_schema field `{}` label is required",
                field.key
            )));
        }
        if field.field_type == PluginConfigFieldType::Select && field.options.is_empty() {
            return Err(PluginError::Manifest(format!(
                "config_schema select field `{}` requires non-empty options",
                field.key
            )));
        }
    }
    Ok(())
}

/// 校验插件 ID 格式合法性。
///
/// # 参数
/// - `id`：插件 ID 字符串
///
/// # 返回值
/// - `PluginResult<()>`：合法返回 `Ok(())`
fn validate_plugin_id(id: &str) -> PluginResult<()> {
    let bytes = id.as_bytes();
    if bytes.is_empty() || bytes.len() > 64 {
        return Err(PluginError::Manifest(
            "id must be 1..=64 ASCII characters".to_string(),
        ));
    }
    if !bytes[0].is_ascii_lowercase() && !bytes[0].is_ascii_digit() {
        return Err(PluginError::Manifest(
            "id must start with lowercase letter or digit".to_string(),
        ));
    }
    if !bytes
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-' || *b == b'_')
    {
        return Err(PluginError::Manifest(
            "id may only contain [a-z0-9_-]".to_string(),
        ));
    }
    Ok(())
}

/// 校验入口脚本相对路径不包含绝对路径或父目录穿越。
///
/// # 参数
/// - `entry`：清单声明的相对入口路径
///
/// # 返回值
/// - `PluginResult<()>`：安全路径返回 `Ok(())`
fn validate_entry_path(entry: &str) -> PluginResult<()> {
    let trimmed = entry.trim();
    if trimmed.is_empty() {
        return Err(PluginError::Manifest("entry is required".to_string()));
    }
    let path = Path::new(trimmed);
    if path.is_absolute() {
        return Err(PluginError::Manifest(
            "entry must be a relative path inside plugin directory".to_string(),
        ));
    }
    for comp in path.components() {
        match comp {
            Component::Normal(_) | Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(PluginError::Manifest(
                    "entry cannot traverse outside plugin directory".to_string(),
                ));
            }
        }
    }
    Ok(())
}

/// 校验单条域名白名单规则（禁止全网通配 `*` 或非法字符）。
///
/// # 参数
/// - `pattern`：域名或 `*.domain.tld` 模式
///
/// # 返回值
/// - `PluginResult<()>`：合法返回 `Ok(())`
pub fn validate_domain_pattern(pattern: &str) -> PluginResult<()> {
    let normalized = pattern.trim().to_ascii_lowercase();
    if normalized.is_empty() {
        return Err(PluginError::Permission(
            "domain allowlist entry cannot be empty".to_string(),
        ));
    }
    if normalized == "*" || normalized == "*.*" {
        return Err(PluginError::Permission(
            "wildcard-all domain pattern is forbidden".to_string(),
        ));
    }
    if normalized.contains("://") || normalized.contains('/') || normalized.contains(':') {
        return Err(PluginError::Permission(format!(
            "domain pattern must be a bare host without scheme/port/path: {pattern}"
        )));
    }
    let host_part = if let Some(rest) = normalized.strip_prefix("*.") {
        if rest.is_empty() || rest.contains('*') || !rest.contains('.') {
            return Err(PluginError::Permission(format!(
                "wildcard domain must specify at least a registrable suffix (e.g. *.example.com): {pattern}"
            )));
        }
        rest
    } else {
        if normalized.contains('*') {
            return Err(PluginError::Permission(format!(
                "wildcard is only allowed as leading `*.` prefix: {pattern}"
            )));
        }
        normalized.as_str()
    };

    let valid_chars = host_part
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.');
    if !valid_chars || host_part.starts_with('.') || host_part.ends_with('.') {
        return Err(PluginError::Permission(format!(
            "invalid domain pattern: {pattern}"
        )));
    }
    Ok(())
}

/// 检查归一化主机名是否匹配单条白名单规则。
///
/// # 参数
/// - `pattern`：白名单规则（精确域名或 `*.example.com`）
/// - `host`：已归一化的目标主机名
///
/// # 返回值
/// - `bool`：匹配返回 `true`
pub fn domain_pattern_matches(pattern: &str, host: &str) -> bool {
    let pat = pattern.trim().trim_end_matches('.').to_ascii_lowercase();
    if let Some(suffix) = pat.strip_prefix("*.") {
        // `*.example.com` 仅匹配子域（如 `api.example.com`），不匹配裸根域 `example.com`
        host.len() > suffix.len() + 1
            && host.ends_with(suffix)
            && host.as_bytes()[host.len() - suffix.len() - 1] == b'.'
    } else {
        host == pat
    }
}
