use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tracing::{info, warn};
use utoipa::ToSchema;

use super::contracts::{
    LyricsSearchRequest, LyricsSearchResponse, MetadataScrapeRequest, MetadataScrapeResponse,
    PlaylistImportRequest, PlaylistImportResponse, ScrobbleRequest, ScrobbleResponse,
    StreamResolveRequest, StreamResolveResponse, TrackSearchRequest, TrackSearchResponse,
};
use super::error::{PluginError, PluginResult};
use super::http_bridge::{HttpBridgePolicy, PluginHttpBridge};
use super::manifest::{PluginCapability, PluginManifest};
use super::runtime::{LoadedPlugin, SandboxBudget};
use crate::core::config::settings::{PluginSettings, Settings};

/// 单目录/批量插件加载报告。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct PluginLoadReport {
    /// 成功加载的插件 ID 列表。
    pub loaded: Vec<String>,
    /// 加载失败的插件条目：`(插件目录或名称, 错误说明)`。
    pub failed: Vec<(String, String)>,
}

/// 面向 API/TUI/MCP 展示的插件摘要信息。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PluginSummary {
    /// 插件唯一 ID。
    pub id: String,
    /// 插件名称。
    pub name: String,
    /// 版本号。
    pub version: String,
    /// 描述。
    pub description: String,
    /// 作者。
    pub author: String,
    /// 已声明的能力列表。
    pub capabilities: Vec<PluginCapability>,
    /// 允许访问的域名白名单。
    pub allowed_domains: Vec<String>,
}

/// `rquickjs` 插件注册表：负责单目录发现加载、权限校验与 5 类扩展点异步调度。
#[derive(Clone)]
pub struct PluginRegistry {
    plugins: Arc<HashMap<String, Arc<LoadedPlugin>>>,
    ordered_ids: Arc<Vec<String>>,
    budget: SandboxBudget,
    report: Arc<PluginLoadReport>,
}

impl Default for PluginRegistry {
    /// 构造空插件注册表。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Self`：空注册表
    fn default() -> Self {
        Self::empty()
    }
}

impl PluginRegistry {
    /// 构造空注册表（插件未启用或无插件目录时使用）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Self`：空注册表
    pub fn empty() -> Self {
        Self {
            plugins: Arc::new(HashMap::new()),
            ordered_ids: Arc::new(Vec::new()),
            budget: SandboxBudget::default(),
            report: Arc::new(PluginLoadReport::default()),
        }
    }

    /// 按全局配置发现并加载全部单目录插件（`plugins/<id>/manifest.json + index.js`）。
    ///
    /// 单个插件解析或校验失败仅记入 `report.failed`，绝不阻断 daemon 启动与其他插件。
    ///
    /// # 参数
    /// - `settings`：全局配置
    ///
    /// # 返回值
    /// - `Self`：已加载的插件注册表
    pub fn load_from_settings(settings: &Settings) -> Self {
        if !settings.plugins.enabled {
            return Self::empty();
        }
        let budget = budget_from_settings(&settings.plugins);
        let base_dir = settings.config_base_dir();
        let dirs: Vec<PathBuf> = settings
            .plugins
            .dirs
            .iter()
            .map(|dir| {
                let path = PathBuf::from(dir);
                if path.is_absolute() {
                    path
                } else {
                    base_dir.join(path)
                }
            })
            .collect();
        Self::load_from_dirs(&dirs, budget, HttpBridgePolicy::default())
    }

    /// 从一组目录加载插件（支持传入自定义预算与 HTTP 策略，方便安全测试）。
    ///
    /// # 参数
    /// - `dirs`：插件父目录列表（每个子目录对应一个插件包）
    /// - `budget`：沙盒资源预算
    /// - `http_policy`：受控 HTTP 桥接安全策略
    ///
    /// # 返回值
    /// - `Self`：加载后的注册表
    pub fn load_from_dirs(
        dirs: &[PathBuf],
        budget: SandboxBudget,
        http_policy: HttpBridgePolicy,
    ) -> Self {
        let mut plugins = HashMap::new();
        let mut ordered_ids = Vec::new();
        let mut report = PluginLoadReport::default();

        for dir in dirs {
            if !dir.is_dir() {
                continue;
            }
            let entries = match std::fs::read_dir(dir) {
                Ok(it) => it,
                Err(err) => {
                    report
                        .failed
                        .push((dir.display().to_string(), format!("read_dir_failed: {err}")));
                    continue;
                }
            };
            let mut subdirs: Vec<PathBuf> = entries
                .filter_map(|entry| entry.ok().map(|e| e.path()))
                .filter(|path| path.symlink_metadata().is_ok_and(|meta| meta.is_dir()))
                .collect();
            subdirs.sort();

            for plugin_dir in subdirs {
                let manifest_path = plugin_dir.join("manifest.json");
                if !manifest_path.is_file() {
                    continue;
                }
                match load_single_plugin_dir(&plugin_dir, http_policy.clone()) {
                    Ok(loaded) => {
                        let id = loaded.manifest.id.clone();
                        if plugins.contains_key(&id) {
                            report.failed.push((
                                plugin_dir.display().to_string(),
                                format!("duplicate plugin id `{id}`"),
                            ));
                            continue;
                        }
                        info!(
                            plugin_id = %id,
                            version = %loaded.manifest.version,
                            capabilities = ?loaded.manifest.capabilities,
                            "loaded rquickjs plugin"
                        );
                        report.loaded.push(id.clone());
                        ordered_ids.push(id.clone());
                        plugins.insert(id, Arc::new(loaded));
                    }
                    Err(err) => {
                        warn!(
                            plugin_dir = %plugin_dir.display(),
                            error = %err,
                            "failed to load plugin"
                        );
                        report
                            .failed
                            .push((plugin_dir.display().to_string(), err.to_string()));
                    }
                }
            }
        }

        Self {
            plugins: Arc::new(plugins),
            ordered_ids: Arc::new(ordered_ids),
            budget,
            report: Arc::new(report),
        }
    }

    /// 返回最近一次插件加载报告。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `&PluginLoadReport`：加载成功与失败明细
    pub fn load_report(&self) -> &PluginLoadReport {
        &self.report
    }

    /// 列出所有已加载插件的公开摘要。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Vec<PluginSummary>`：按加载顺序排列的插件摘要
    pub fn list_plugins(&self) -> Vec<PluginSummary> {
        self.ordered_ids
            .iter()
            .filter_map(|id| self.plugins.get(id))
            .map(|p| PluginSummary {
                id: p.manifest.id.clone(),
                name: p.manifest.name.clone(),
                version: p.manifest.version.clone(),
                description: p.manifest.description.clone(),
                author: p.manifest.author.clone(),
                capabilities: p.manifest.capabilities.clone(),
                allowed_domains: p.manifest.permissions.domains.clone(),
            })
            .collect()
    }

    /// 获取指定插件绑定的受控 HTTP 桥接器（用于流缓存下载与封面下载）。
    ///
    /// # 参数
    /// - `plugin_id`：插件 ID
    ///
    /// # 返回值
    /// - `PluginResult<Arc<PluginHttpBridge>>`：该插件的受控 HTTP 桥接器
    pub fn http_bridge_for(&self, plugin_id: &str) -> PluginResult<Arc<PluginHttpBridge>> {
        let plugin = self
            .plugins
            .get(plugin_id)
            .ok_or_else(|| PluginError::NotFound(plugin_id.to_string()))?;
        Ok(plugin.http_bridge())
    }

    /// 扩展点 1A：音源搜索（可指定单插件或聚合所有 `source` 插件）。
    ///
    /// # 参数
    /// - `plugin_id`：可选指定插件 ID（`None` 时遍历所有声明 `Source` 的插件聚合）
    /// - `req`：曲目搜索请求
    ///
    /// # 返回值
    /// - `PluginResult<TrackSearchResponse>`：聚合后的搜索曲目列表
    pub async fn search_tracks(
        &self,
        plugin_id: Option<&str>,
        req: &TrackSearchRequest,
    ) -> PluginResult<TrackSearchResponse> {
        let targets = self.resolve_targets(plugin_id, PluginCapability::Source)?;
        let mut tracks = Vec::new();
        for plugin in targets {
            let resp: TrackSearchResponse = plugin.invoke("searchTracks", req, self.budget).await?;
            for mut track in resp.tracks {
                track.plugin_id = Some(plugin.manifest.id.clone());
                tracks.push(track);
            }
        }
        Ok(TrackSearchResponse { tracks })
    }

    /// 扩展点 1B：解析指定插件某首曲目的可播放/可下载音频流地址。
    ///
    /// # 参数
    /// - `plugin_id`：音源插件 ID
    /// - `req`：流解析请求
    ///
    /// # 返回值
    /// - `PluginResult<StreamResolveResponse>`：音频流 URL、格式与头信息
    pub async fn resolve_stream(
        &self,
        plugin_id: &str,
        req: &StreamResolveRequest,
    ) -> PluginResult<StreamResolveResponse> {
        let plugin = self.get_with_capability(plugin_id, PluginCapability::Source)?;
        let resp: StreamResolveResponse = plugin.invoke("resolveStream", req, self.budget).await?;
        // 提前校验返回的音频流 URL 也必须落在插件白名单内，防止借宿主机下载绕过限制
        plugin.http_bridge().validate_url(&resp.url)?;
        Ok(resp)
    }

    /// 扩展点 2：搜索歌词（支持指定单插件或聚合所有 `lyrics` 插件）。
    ///
    /// # 参数
    /// - `plugin_id`：可选指定歌词插件 ID
    /// - `req`：歌词搜索请求
    ///
    /// # 返回值
    /// - `PluginResult<LyricsSearchResponse>`：候选歌词列表
    pub async fn search_lyrics(
        &self,
        plugin_id: Option<&str>,
        req: &LyricsSearchRequest,
    ) -> PluginResult<LyricsSearchResponse> {
        let targets = self.resolve_targets(plugin_id, PluginCapability::Lyrics)?;
        let mut candidates = Vec::new();
        for plugin in targets {
            let resp: LyricsSearchResponse =
                plugin.invoke("searchLyrics", req, self.budget).await?;
            for mut candidate in resp.candidates {
                candidate.plugin_id = Some(plugin.manifest.id.clone());
                candidates.push(candidate);
            }
        }
        Ok(LyricsSearchResponse { candidates })
    }

    /// 扩展点 3：刮削元数据与专辑封面。
    ///
    /// # 参数
    /// - `plugin_id`：可选指定元数据刮削插件 ID
    /// - `req`：元数据刮削请求
    ///
    /// # 返回值
    /// - `PluginResult<MetadataScrapeResponse>`：元数据候选列表
    pub async fn scrape_metadata(
        &self,
        plugin_id: Option<&str>,
        req: &MetadataScrapeRequest,
    ) -> PluginResult<MetadataScrapeResponse> {
        let targets = self.resolve_targets(plugin_id, PluginCapability::Metadata)?;
        let mut candidates = Vec::new();
        for plugin in targets {
            let resp: MetadataScrapeResponse =
                plugin.invoke("scrapeMetadata", req, self.budget).await?;
            for mut candidate in resp.candidates {
                candidate.plugin_id = Some(plugin.manifest.id.clone());
                candidates.push(candidate);
            }
        }
        Ok(MetadataScrapeResponse { candidates })
    }

    /// 扩展点 4：向所有或指定 `scrobbler` 插件上报播放状态/听歌记录。
    ///
    /// # 参数
    /// - `plugin_id`：可选指定 Scrobbler 插件 ID
    /// - `req`：播放上报载荷
    ///
    /// # 返回值
    /// - `PluginResult<Vec<ScrobbleResponse>>`：各 Scrobbler 插件响应
    pub async fn scrobble(
        &self,
        plugin_id: Option<&str>,
        req: &ScrobbleRequest,
    ) -> PluginResult<Vec<ScrobbleResponse>> {
        let targets = self.resolve_targets(plugin_id, PluginCapability::Scrobbler)?;
        let mut responses = Vec::new();
        for plugin in targets {
            let mut resp: ScrobbleResponse = plugin.invoke("scrobble", req, self.budget).await?;
            resp.plugin_id = Some(plugin.manifest.id.clone());
            responses.push(resp);
        }
        Ok(responses)
    }

    /// 扩展点 5：从外部歌单链接/ID 导入歌单曲目。
    ///
    /// # 参数
    /// - `plugin_id`：歌单导入插件 ID
    /// - `req`：导入请求
    ///
    /// # 返回值
    /// - `PluginResult<PlaylistImportResponse>`：导入的歌单与曲目列表
    pub async fn import_playlist(
        &self,
        plugin_id: &str,
        req: &PlaylistImportRequest,
    ) -> PluginResult<PlaylistImportResponse> {
        let plugin = self.get_with_capability(plugin_id, PluginCapability::PlaylistImport)?;
        let mut resp: PlaylistImportResponse =
            plugin.invoke("importPlaylist", req, self.budget).await?;
        resp.plugin_id = Some(plugin.manifest.id.clone());
        for track in &mut resp.tracks {
            if track.plugin_id.is_none() {
                track.plugin_id = Some(plugin.manifest.id.clone());
            }
        }
        Ok(resp)
    }

    /// 查找指定插件并校验其是否声明了所需能力。
    ///
    /// # 参数
    /// - `plugin_id`：插件 ID
    /// - `capability`：所需扩展点能力
    ///
    /// # 返回值
    /// - `PluginResult<Arc<LoadedPlugin>>`：匹配插件句柄
    fn get_with_capability(
        &self,
        plugin_id: &str,
        capability: PluginCapability,
    ) -> PluginResult<Arc<LoadedPlugin>> {
        let plugin = self
            .plugins
            .get(plugin_id)
            .ok_or_else(|| PluginError::NotFound(plugin_id.to_string()))?;
        if !plugin.manifest.has_capability(capability) {
            return Err(PluginError::MissingCapability(format!(
                "plugin `{plugin_id}` does not declare capability `{}`",
                capability.as_str()
            )));
        }
        Ok(Arc::clone(plugin))
    }

    /// 解析目标插件列表（显式指定时仅返回该插件，否则返回所有具备该能力的插件）。
    ///
    /// # 参数
    /// - `plugin_id`：可选指定插件 ID
    /// - `capability`：所需能力
    ///
    /// # 返回值
    /// - `PluginResult<Vec<Arc<LoadedPlugin>>>`：待调用插件列表
    fn resolve_targets(
        &self,
        plugin_id: Option<&str>,
        capability: PluginCapability,
    ) -> PluginResult<Vec<Arc<LoadedPlugin>>> {
        if let Some(id) = plugin_id {
            return Ok(vec![self.get_with_capability(id, capability)?]);
        }
        let targets: Vec<Arc<LoadedPlugin>> = self
            .ordered_ids
            .iter()
            .filter_map(|id| self.plugins.get(id))
            .filter(|plugin| plugin.manifest.has_capability(capability))
            .cloned()
            .collect();
        if targets.is_empty() {
            return Err(PluginError::MissingCapability(format!(
                "no loaded plugin provides capability `{}`",
                capability.as_str()
            )));
        }
        Ok(targets)
    }
}

/// 从配置构造沙盒预算。
///
/// # 参数
/// - `settings`：插件配置项
///
/// # 返回值
/// - `SandboxBudget`：内存/栈/超时预算
fn budget_from_settings(settings: &PluginSettings) -> SandboxBudget {
    SandboxBudget {
        max_memory_bytes: settings.max_memory_bytes.max(1024 * 1024),
        max_stack_bytes: settings.max_stack_bytes.max(64 * 1024),
        timeout_ms: settings.timeout_ms.max(100),
    }
}

/// 从单个插件目录读取 `manifest.json` 与入口 JS 文件。
///
/// # 参数
/// - `plugin_dir`：单插件目录路径
/// - `http_policy`：受控 HTTP 桥接安全策略
///
/// # 返回值
/// - `PluginResult<LoadedPlugin>`：校验通过的插件实例
fn load_single_plugin_dir(
    plugin_dir: &Path,
    http_policy: HttpBridgePolicy,
) -> PluginResult<LoadedPlugin> {
    // 清单和入口脚本都属于不可信输入；禁止经链接读取插件包之外的文件。
    let root = plugin_dir.canonicalize()?;
    let read = |path: &Path, limit: u64| -> PluginResult<String> {
        let bytes = crate::domain::library::assets::read_asset(path, limit)
            .map_err(|err| PluginError::Io(format!("plugin_file_rejected: {err}")))?;
        String::from_utf8(bytes).map_err(|_| PluginError::Io("invalid plugin file encoding".into()))
    };
    let manifest = PluginManifest::parse(&read(&root.join("manifest.json"), 256 * 1024)?)?;
    let script_source = read(&manifest.entry_path(&root)?, 4 * 1024 * 1024)?;
    LoadedPlugin::new(manifest, script_source, http_policy)
}
