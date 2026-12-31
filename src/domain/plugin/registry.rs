use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use serde::{Deserialize, Serialize};
use tracing::{info, warn};
use utoipa::ToSchema;

use super::contracts::{
    DiscoverDetailRequest, DiscoverDetailResponse, DiscoverSheetTagsResponse,
    DiscoverSheetsRequest, DiscoverSheetsResponse, DiscoverTopListsResponse, LyricsSearchRequest,
    LyricsSearchResponse, MetadataScrapeRequest, MetadataScrapeResponse, PlaylistImportRequest,
    PlaylistImportResponse, ScrobbleRequest, ScrobbleResponse, StreamResolveRequest,
    StreamResolveResponse, TrackSearchRequest, TrackSearchResponse,
};
use super::error::{PluginError, PluginResult};
use super::http_bridge::{HttpBridgePolicy, PluginHttpBridge};
use super::installer::{install_plugin_zip_to_dir, remove_plugin_dir_safely};
use super::manifest::{PluginCapability, PluginConfigField, PluginManifest};
use super::runtime::{LoadedPlugin, PluginInvocationContext, SandboxBudget};
use super::store::{
    DEFAULT_PLUGIN_PRIORITY, PluginPersistedState, PluginStore, resolve_effective_config,
};
use crate::core::config::settings::{PluginSettings, Settings};

/// 单目录/批量插件加载报告。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct PluginLoadReport {
    /// 成功加载的插件 ID 列表。
    pub loaded: Vec<String>,
    /// 加载失败的插件条目：`(插件目录或名称, 错误说明)`。
    pub failed: Vec<(String, String)>,
}

/// 面向 API/WebUI/TUI/MCP 展示的插件摘要与运行态信息。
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
    /// 可选主页 URL。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
    /// 可选仓库 URL。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    /// 可选最低 Melo 版本要求。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_melo_version: Option<String>,
    /// 已声明的能力列表。
    pub capabilities: Vec<PluginCapability>,
    /// 允许访问的域名白名单。
    pub allowed_domains: Vec<String>,
    /// 当前是否启用参与聚合调度。
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// 聚合优先级（数值越小越优先，默认 `100`）。
    #[serde(default = "default_priority")]
    pub priority: i32,
    /// 清单声明的用户配置表单定义。
    #[serde(default)]
    pub config_schema: Vec<PluginConfigField>,
    /// 当前生效配置值（所有 `secret` 类型均已脱敏为空串，不返回明文）。
    #[serde(default)]
    pub config_values: BTreeMap<String, serde_json::Value>,
    /// 已配置非空值的 `secret` 字段键名列表（便于前端提示「已配置」）。
    #[serde(default)]
    pub configured_secret_keys: Vec<String>,
    /// 是否支持通过 API 卸载删除（位于受管插件目录内）。
    #[serde(default)]
    pub removable: bool,
}

fn default_true() -> bool {
    true
}

fn default_priority() -> i32 {
    DEFAULT_PLUGIN_PRIORITY
}

/// 内部可变快照（受 `RwLock` 保护，支持免重启热重载与插件安装/卸载）。
#[derive(Default)]
struct RegistryInner {
    plugins: HashMap<String, Arc<LoadedPlugin>>,
    plugin_dirs_by_id: HashMap<String, PathBuf>,
    ordered_ids: Vec<String>,
    report: PluginLoadReport,
}

/// `rquickjs` 插件注册表：负责单目录发现加载、热重载、ZIP 安装卸载、状态持久化与 5 类扩展点异步调度。
#[derive(Clone)]
pub struct PluginRegistry {
    inner: Arc<RwLock<RegistryInner>>,
    dirs: Arc<Vec<PathBuf>>,
    budget: SandboxBudget,
    http_policy: HttpBridgePolicy,
    store: Option<PluginStore>,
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
            inner: Arc::new(RwLock::new(RegistryInner::default())),
            dirs: Arc::new(Vec::new()),
            budget: SandboxBudget::default(),
            http_policy: HttpBridgePolicy::default(),
            store: None,
        }
    }

    /// 按全局配置发现并加载全部单目录插件（`plugins/<id>/manifest.json + index.js`），并绑定 SQLite 插件状态/缓存仓储。
    ///
    /// 单个插件解析或校验失败仅记入 `report.failed`，绝不阻断 daemon 启动与其他插件。
    ///
    /// # 参数
    /// - `settings`：全局配置
    ///
    /// # 返回值
    /// - `Self`：已加载的插件注册表
    pub fn load_from_settings(settings: &Settings) -> Self {
        let policy = HttpBridgePolicy {
            allow_fake_ip_proxy: settings.plugins.allow_fake_ip_proxy,
            proxy_url: settings.plugins.proxy_url.clone(),
            ..HttpBridgePolicy::default()
        };
        Self::load_from_settings_with_policy(settings, policy)
    }

    /// 按全局配置与指定 HTTP 策略加载插件（供集成测试允许本地回环 Mock 使用）。
    ///
    /// # 参数
    /// - `settings`：全局配置
    /// - `http_policy`：受控 HTTP 桥接安全策略
    ///
    /// # 返回值
    /// - `Self`：已加载并绑定 SQLite 仓储的插件注册表
    pub fn load_from_settings_with_policy(
        settings: &Settings,
        http_policy: HttpBridgePolicy,
    ) -> Self {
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
        let mut reg = Self::load_from_dirs(&dirs, budget, http_policy);
        reg.store = Some(PluginStore::new(settings.clone()));
        reg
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
        let inner = scan_plugin_dirs(dirs, &http_policy);
        Self {
            inner: Arc::new(RwLock::new(inner)),
            dirs: Arc::new(dirs.to_vec()),
            budget,
            http_policy,
            store: None,
        }
    }

    /// 为当前注册表附加 SQLite 持久化仓储（供测试与按需注入）。
    ///
    /// # 参数
    /// - `settings`：含数据库路径的全局配置
    ///
    /// # 返回值
    /// - `Self`：绑定 SQLite 仓储后的注册表
    pub fn with_store(mut self, settings: Settings) -> Self {
        self.store = Some(PluginStore::new(settings));
        self
    }

    /// 返回沙盒执行资源预算。
    pub fn budget(&self) -> SandboxBudget {
        self.budget
    }

    /// 返回最近一次插件加载报告快照。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `PluginLoadReport`：加载成功与失败明细
    pub fn load_report(&self) -> PluginLoadReport {
        self.inner
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .report
            .clone()
    }

    /// 重新扫描已配置的插件目录并原子热替换已加载插件集合。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `PluginLoadReport`：本次热重载的加载成功与失败报告
    pub fn reload(&self) -> PluginLoadReport {
        let fresh = scan_plugin_dirs(&self.dirs, &self.http_policy);
        let report = fresh.report.clone();
        let mut guard = self.inner.write().unwrap_or_else(|p| p.into_inner());
        *guard = fresh;
        report
    }

    /// 列出所有已加载插件的同步快照（不含 SQLite 运行态覆盖；适合无 DB 的测试/摘要调用）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Vec<PluginSummary>`：按加载顺序排列的插件摘要
    pub fn list_plugins(&self) -> Vec<PluginSummary> {
        let guard = self.inner.read().unwrap_or_else(|p| p.into_inner());
        guard
            .ordered_ids
            .iter()
            .filter_map(|id| guard.plugins.get(id))
            .map(|plugin| {
                let removable = guard.plugin_dirs_by_id.contains_key(&plugin.manifest.id);
                build_plugin_summary(&plugin.manifest, None, removable)
            })
            .collect()
    }

    /// 列出所有已加载插件并合并 SQLite 运行态（启停、优先级、脱敏配置），按 `(priority ASC, id ASC)` 排序。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `PluginResult<Vec<PluginSummary>>`：合并运行态并排序后的插件清单
    pub async fn list_plugins_with_state(&self) -> PluginResult<Vec<PluginSummary>> {
        let states = self.load_all_states_map().await?;
        let snapshot: Vec<(Arc<LoadedPlugin>, bool)> = {
            let guard = self.inner.read().unwrap_or_else(|p| p.into_inner());
            guard
                .ordered_ids
                .iter()
                .filter_map(|id| {
                    guard
                        .plugins
                        .get(id)
                        .map(|p| (Arc::clone(p), guard.plugin_dirs_by_id.contains_key(id)))
                })
                .collect()
        };

        let mut list: Vec<PluginSummary> = snapshot
            .into_iter()
            .map(|(plugin, removable)| {
                let persisted = states.get(&plugin.manifest.id);
                build_plugin_summary(&plugin.manifest, persisted, removable)
            })
            .collect();

        list.sort_by(|a, b| a.priority.cmp(&b.priority).then_with(|| a.id.cmp(&b.id)));
        Ok(list)
    }

    /// 更新指定插件的启停状态、聚合优先级或声明式表单配置。
    ///
    /// # 参数
    /// - `plugin_id`：目标插件 ID
    /// - `enabled`：可选启停状态
    /// - `priority`：可选聚合优先级
    /// - `config_patch`：可选配置项补丁（`secret` 为 `null` 或缺省时保留原值，空串清空）
    ///
    /// # 返回值
    /// - `PluginResult<PluginSummary>`：更新后的脱敏插件摘要
    pub async fn update_plugin_state(
        &self,
        plugin_id: &str,
        enabled: Option<bool>,
        priority: Option<i32>,
        config_patch: Option<&BTreeMap<String, serde_json::Value>>,
    ) -> PluginResult<PluginSummary> {
        let (plugin, removable) = {
            let guard = self.inner.read().unwrap_or_else(|p| p.into_inner());
            let plugin = guard
                .plugins
                .get(plugin_id)
                .cloned()
                .ok_or_else(|| PluginError::NotFound(plugin_id.to_string()))?;
            let removable = guard.plugin_dirs_by_id.contains_key(plugin_id);
            (plugin, removable)
        };
        let store = self.store.as_ref().ok_or_else(|| {
            PluginError::Io("plugin state store is not configured on this registry".to_string())
        })?;
        let saved = store
            .upsert_state(&plugin.manifest, enabled, priority, config_patch)
            .await?;
        Ok(build_plugin_summary(
            &plugin.manifest,
            Some(&saved),
            removable,
        ))
    }

    /// 从上传的 `.zip` 字节安装或升级插件，完成后自动热重载并返回最新插件摘要。
    ///
    /// # 参数
    /// - `zip_bytes`：插件 `.zip` 压缩包原始字节
    ///
    /// # 返回值
    /// - `PluginResult<PluginSummary>`：安装并重载后的插件摘要
    pub async fn install_zip_bytes(&self, zip_bytes: &[u8]) -> PluginResult<PluginSummary> {
        let install_root = self.dirs.first().cloned().ok_or_else(|| {
            PluginError::Io("no writable plugin directory configured".to_string())
        })?;
        let manifest = install_plugin_zip_to_dir(zip_bytes, &install_root)?;
        let report = self.reload();
        if !report.loaded.iter().any(|id| id == &manifest.id) {
            let err_detail = report
                .failed
                .iter()
                .find(|(path, _)| path.contains(&manifest.id))
                .map(|(_, msg)| msg.clone())
                .unwrap_or_else(|| "plugin failed to load after extraction".to_string());
            return Err(PluginError::Script(err_detail));
        }
        let all = self.list_plugins_with_state().await?;
        all.into_iter()
            .find(|p| p.id == manifest.id)
            .ok_or(PluginError::NotFound(manifest.id))
    }

    /// 卸载指定插件：移除受管插件目录、清理 SQLite 状态与 KV 缓存并触发热重载。
    ///
    /// # 参数
    /// - `plugin_id`：待卸载的插件 ID
    ///
    /// # 返回值
    /// - `PluginResult<()>`：卸载结果
    pub async fn uninstall_plugin(&self, plugin_id: &str) -> PluginResult<()> {
        let plugin_dir = {
            let guard = self.inner.read().unwrap_or_else(|p| p.into_inner());
            if !guard.plugins.contains_key(plugin_id) {
                return Err(PluginError::NotFound(plugin_id.to_string()));
            }
            guard
                .plugin_dirs_by_id
                .get(plugin_id)
                .cloned()
                .ok_or_else(|| {
                    PluginError::Permission(format!(
                        "plugin `{plugin_id}` is not removable from managed plugin dirs"
                    ))
                })?
        };
        remove_plugin_dir_safely(&plugin_dir, &self.dirs)?;
        if let Some(store) = &self.store {
            store.delete_plugin_data(plugin_id).await?;
        }
        let _ = self.reload();
        Ok(())
    }

    /// 获取指定插件实例句柄（供聚合刮削编排器复用）。
    ///
    /// # 参数
    /// - `plugin_id`：插件 ID
    ///
    /// # 返回值
    /// - `PluginResult<Arc<LoadedPlugin>>`：插件实例
    pub fn get_plugin(&self, plugin_id: &str) -> PluginResult<Arc<LoadedPlugin>> {
        let guard = self.inner.read().unwrap_or_else(|p| p.into_inner());
        guard
            .plugins
            .get(plugin_id)
            .cloned()
            .ok_or_else(|| PluginError::NotFound(plugin_id.to_string()))
    }

    /// 获取指定插件绑定的受控 HTTP 桥接器（用于流缓存下载与封面下载）。
    ///
    /// # 参数
    /// - `plugin_id`：插件 ID
    ///
    /// # 返回值
    /// - `PluginResult<Arc<PluginHttpBridge>>`：该插件的受控 HTTP 桥接器
    pub fn http_bridge_for(&self, plugin_id: &str) -> PluginResult<Arc<PluginHttpBridge>> {
        Ok(self.get_plugin(plugin_id)?.http_bridge())
    }

    /// 构造指定插件本次调用的宿主机上下文（注入最新配置、日志脱敏词与 SQLite KV 缓存）。
    ///
    /// # 参数
    /// - `plugin`：目标插件实例
    ///
    /// # 返回值
    /// - `PluginInvocationContext`：沙盒调用上下文
    pub async fn invocation_context_for(&self, plugin: &LoadedPlugin) -> PluginInvocationContext {
        let persisted = match &self.store {
            Some(store) => store.load_state(&plugin.manifest.id).await.ok().flatten(),
            None => None,
        };
        let effective = resolve_effective_config(&plugin.manifest, persisted.as_ref());
        PluginInvocationContext {
            config_values: effective.runtime_values,
            secret_values_for_redaction: effective.secret_values_for_redaction,
            store: self.store.clone(),
        }
    }

    /// 解析已启用且具备指定能力的插件列表，按 `(priority ASC, id ASC)` 排序。
    ///
    /// # 参数
    /// - `plugin_id`：可选指定插件 ID（显式指定时校验能力且要求未禁用）
    /// - `capability`：所需扩展点能力
    ///
    /// # 返回值
    /// - `PluginResult<Vec<Arc<LoadedPlugin>>>`：按优先级排序的待调用插件列表
    pub async fn resolve_enabled_targets_ordered(
        &self,
        plugin_id: Option<&str>,
        capability: PluginCapability,
    ) -> PluginResult<Vec<Arc<LoadedPlugin>>> {
        let states = self.load_all_states_map().await?;
        if let Some(id) = plugin_id {
            let plugin = self.get_with_capability(id, capability)?;
            if states.get(id).is_some_and(|s| !s.enabled) {
                return Err(PluginError::MissingCapability(format!(
                    "plugin `{id}` is disabled"
                )));
            }
            return Ok(vec![plugin]);
        }

        let mut candidates: Vec<(i32, String, Arc<LoadedPlugin>)> = {
            let guard = self.inner.read().unwrap_or_else(|p| p.into_inner());
            guard
                .ordered_ids
                .iter()
                .filter_map(|id| guard.plugins.get(id))
                .filter(|plugin| plugin.manifest.has_capability(capability))
                .filter(|plugin| {
                    states
                        .get(&plugin.manifest.id)
                        .is_none_or(|state| state.enabled)
                })
                .map(|plugin| {
                    let priority = states
                        .get(&plugin.manifest.id)
                        .map_or(DEFAULT_PLUGIN_PRIORITY, |state| state.priority);
                    (priority, plugin.manifest.id.clone(), Arc::clone(plugin))
                })
                .collect()
        };

        if candidates.is_empty() {
            return Err(PluginError::MissingCapability(format!(
                "no enabled plugin provides capability `{}`",
                capability.as_str()
            )));
        }

        candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        Ok(candidates.into_iter().map(|(_, _, p)| p).collect())
    }

    /// 扩展点 1A：音源搜索（可指定单插件或聚合所有已启用的 `source` 插件）。
    ///
    /// # 参数
    /// - `plugin_id`：可选指定插件 ID（`None` 时按优先级遍历所有已启用 `Source` 插件聚合）
    /// - `req`：曲目搜索请求
    ///
    /// # 返回值
    /// - `PluginResult<TrackSearchResponse>`：聚合后的搜索曲目列表
    pub async fn search_tracks(
        &self,
        plugin_id: Option<&str>,
        req: &TrackSearchRequest,
    ) -> PluginResult<TrackSearchResponse> {
        let targets = self
            .resolve_enabled_targets_ordered(plugin_id, PluginCapability::Source)
            .await?;
        let mut tracks = Vec::new();
        for plugin in targets {
            let ctx = self.invocation_context_for(&plugin).await;
            let resp: TrackSearchResponse = plugin
                .invoke_with_context("searchTracks", req, self.budget, ctx)
                .await?;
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
        let targets = self
            .resolve_enabled_targets_ordered(Some(plugin_id), PluginCapability::Source)
            .await?;
        let plugin = &targets[0];
        let ctx = self.invocation_context_for(plugin).await;
        let resp: StreamResolveResponse = plugin
            .invoke_with_context("resolveStream", req, self.budget, ctx)
            .await?;
        // 提前校验返回的音频流 URL 也必须落在插件白名单内，防止借宿主机下载绕过限制
        plugin.http_bridge().validate_url(&resp.url)?;
        Ok(resp)
    }

    /// 扩展点 2：搜索歌词（支持指定单插件或聚合所有已启用的 `lyrics` 插件）。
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
        let targets = self
            .resolve_enabled_targets_ordered(plugin_id, PluginCapability::Lyrics)
            .await?;
        let mut candidates = Vec::new();
        for plugin in targets {
            let ctx = self.invocation_context_for(&plugin).await;
            let resp: LyricsSearchResponse = plugin
                .invoke_with_context("searchLyrics", req, self.budget, ctx)
                .await?;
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
        let targets = self
            .resolve_enabled_targets_ordered(plugin_id, PluginCapability::Metadata)
            .await?;
        let mut candidates = Vec::new();
        for plugin in targets {
            let ctx = self.invocation_context_for(&plugin).await;
            let resp: MetadataScrapeResponse = plugin
                .invoke_with_context("scrapeMetadata", req, self.budget, ctx)
                .await?;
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
        let targets = self
            .resolve_enabled_targets_ordered(plugin_id, PluginCapability::Scrobbler)
            .await?;
        let mut responses = Vec::new();
        for plugin in targets {
            let ctx = self.invocation_context_for(&plugin).await;
            let mut resp: ScrobbleResponse = plugin
                .invoke_with_context("scrobble", req, self.budget, ctx)
                .await?;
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
        let targets = self
            .resolve_enabled_targets_ordered(Some(plugin_id), PluginCapability::PlaylistImport)
            .await?;
        let plugin = &targets[0];
        let ctx = self.invocation_context_for(plugin).await;
        let mut resp: PlaylistImportResponse = plugin
            .invoke_with_context("importPlaylist", req, self.budget, ctx)
            .await?;
        resp.plugin_id = Some(plugin.manifest.id.clone());
        for track in &mut resp.tracks {
            if track.plugin_id.is_none() {
                track.plugin_id = Some(plugin.manifest.id.clone());
            }
        }
        Ok(resp)
    }

    /// 宿主托管发现页缓存默认 TTL（秒）：榜单 30m、标签 24h、歌单/详情 15m，最大允许 7 天。
    async fn invoke_discover_cached<Out, F, Fut>(
        &self,
        plugin: &LoadedPlugin,
        cache_key: String,
        ttl_seconds: u64,
        force_refresh: bool,
        fetch: F,
    ) -> PluginResult<Out>
    where
        Out: serde::Serialize + serde::de::DeserializeOwned,
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = PluginResult<Out>>,
    {
        let effective_ttl = ttl_seconds.min(7 * 24 * 3600);
        if effective_ttl > 0
            && !force_refresh
            && let Some(store) = &self.store
            && let Ok(Some(raw)) = store.cache_get(&plugin.manifest.id, &cache_key).await
            && let Ok(parsed) = serde_json::from_str::<Out>(&raw)
        {
            return Ok(parsed);
        }

        let value = fetch().await?;
        if effective_ttl > 0
            && let Some(store) = &self.store
            && let Ok(serialized) = serde_json::to_string(&value)
        {
            let _ = store
                .host_cache_set(
                    &plugin.manifest.id,
                    &cache_key,
                    &serialized,
                    i64::try_from(effective_ttl).unwrap_or(i64::MAX),
                )
                .await;
        }
        Ok(value)
    }

    /// 扩展点 6A：获取发现页排行榜分组列表（`getTopLists`，支持宿主 SQLite 缓存与 `manifest.cache` TTL）。
    pub async fn discover_top_lists(
        &self,
        plugin_id: &str,
        force_refresh: bool,
    ) -> PluginResult<DiscoverTopListsResponse> {
        let targets = self
            .resolve_enabled_targets_ordered(Some(plugin_id), PluginCapability::Discover)
            .await?;
        let plugin = &targets[0];
        let ttl = plugin.manifest.cache.top_lists_ttl_seconds.unwrap_or(1800);
        self.invoke_discover_cached(
            plugin,
            "__host:discover:top_lists".to_string(),
            ttl,
            force_refresh,
            || async {
                let ctx = self.invocation_context_for(plugin).await;
                let mut resp: DiscoverTopListsResponse = plugin
                    .invoke_with_context("getTopLists", &serde_json::json!({}), self.budget, ctx)
                    .await?;
                resp.plugin_id = Some(plugin.manifest.id.clone());
                Ok(resp)
            },
        )
        .await
    }

    /// 扩展点 6B：获取指定排行榜的曲目详情（`getTopListDetail`，支持宿主 SQLite 缓存）。
    pub async fn discover_top_list_detail(
        &self,
        plugin_id: &str,
        req: &DiscoverDetailRequest,
        force_refresh: bool,
    ) -> PluginResult<DiscoverDetailResponse> {
        let targets = self
            .resolve_enabled_targets_ordered(Some(plugin_id), PluginCapability::Discover)
            .await?;
        let plugin = &targets[0];
        let ttl = plugin.manifest.cache.detail_ttl_seconds.unwrap_or(900);
        let cache_key = format!(
            "__host:discover:tl:{}:{}:{}",
            req.id,
            req.page.unwrap_or(1),
            req.limit.unwrap_or(50)
        );
        self.invoke_discover_cached(plugin, cache_key, ttl, force_refresh, || async {
            let ctx = self.invocation_context_for(plugin).await;
            let mut resp: DiscoverDetailResponse = plugin
                .invoke_with_context("getTopListDetail", req, self.budget, ctx)
                .await?;
            resp.plugin_id = Some(plugin.manifest.id.clone());
            for track in &mut resp.tracks {
                if track.plugin_id.is_none() {
                    track.plugin_id = Some(plugin.manifest.id.clone());
                }
            }
            Ok(resp)
        })
        .await
    }

    /// 扩展点 6C：获取推荐歌单分类标签（`getRecommendSheetTags`，支持宿主 SQLite 缓存）。
    pub async fn discover_sheet_tags(
        &self,
        plugin_id: &str,
        force_refresh: bool,
    ) -> PluginResult<DiscoverSheetTagsResponse> {
        let targets = self
            .resolve_enabled_targets_ordered(Some(plugin_id), PluginCapability::Discover)
            .await?;
        let plugin = &targets[0];
        let ttl = plugin
            .manifest
            .cache
            .sheet_tags_ttl_seconds
            .unwrap_or(86_400);
        self.invoke_discover_cached(
            plugin,
            "__host:discover:sheet_tags".to_string(),
            ttl,
            force_refresh,
            || async {
                let ctx = self.invocation_context_for(plugin).await;
                let mut resp: DiscoverSheetTagsResponse = plugin
                    .invoke_with_context(
                        "getRecommendSheetTags",
                        &serde_json::json!({}),
                        self.budget,
                        ctx,
                    )
                    .await?;
                resp.plugin_id = Some(plugin.manifest.id.clone());
                Ok(resp)
            },
        )
        .await
    }

    /// 扩展点 6D：按分类分页获取推荐歌单列表（`getRecommendSheets`，支持宿主 SQLite 缓存）。
    pub async fn discover_sheets(
        &self,
        plugin_id: &str,
        req: &DiscoverSheetsRequest,
        force_refresh: bool,
    ) -> PluginResult<DiscoverSheetsResponse> {
        let targets = self
            .resolve_enabled_targets_ordered(Some(plugin_id), PluginCapability::Discover)
            .await?;
        let plugin = &targets[0];
        let ttl = plugin.manifest.cache.sheets_ttl_seconds.unwrap_or(900);
        let tag_key = req.tag.as_deref().unwrap_or("all");
        let cache_key = format!(
            "__host:discover:sheets:{}:{}:{}",
            tag_key,
            req.page.unwrap_or(1),
            req.limit.unwrap_or(24)
        );
        self.invoke_discover_cached(plugin, cache_key, ttl, force_refresh, || async {
            let ctx = self.invocation_context_for(plugin).await;
            let mut resp: DiscoverSheetsResponse = plugin
                .invoke_with_context("getRecommendSheets", req, self.budget, ctx)
                .await?;
            resp.plugin_id = Some(plugin.manifest.id.clone());
            Ok(resp)
        })
        .await
    }

    /// 扩展点 6E：获取指定推荐歌单详情与曲目列表（`getSheetDetail`，支持宿主 SQLite 缓存）。
    pub async fn discover_sheet_detail(
        &self,
        plugin_id: &str,
        req: &DiscoverDetailRequest,
        force_refresh: bool,
    ) -> PluginResult<DiscoverDetailResponse> {
        let targets = self
            .resolve_enabled_targets_ordered(Some(plugin_id), PluginCapability::Discover)
            .await?;
        let plugin = &targets[0];
        let ttl = plugin.manifest.cache.detail_ttl_seconds.unwrap_or(900);
        let cache_key = format!(
            "__host:discover:sheet:{}:{}:{}",
            req.id,
            req.page.unwrap_or(1),
            req.limit.unwrap_or(50)
        );
        self.invoke_discover_cached(plugin, cache_key, ttl, force_refresh, || async {
            let ctx = self.invocation_context_for(plugin).await;
            let mut resp: DiscoverDetailResponse = plugin
                .invoke_with_context("getSheetDetail", req, self.budget, ctx)
                .await?;
            resp.plugin_id = Some(plugin.manifest.id.clone());
            for track in &mut resp.tracks {
                if track.plugin_id.is_none() {
                    track.plugin_id = Some(plugin.manifest.id.clone());
                }
            }
            Ok(resp)
        })
        .await
    }

    async fn load_all_states_map(&self) -> PluginResult<HashMap<String, PluginPersistedState>> {
        match &self.store {
            Some(store) => store.load_all_states().await,
            None => Ok(HashMap::new()),
        }
    }

    fn get_with_capability(
        &self,
        plugin_id: &str,
        capability: PluginCapability,
    ) -> PluginResult<Arc<LoadedPlugin>> {
        let plugin = self.get_plugin(plugin_id)?;
        if !plugin.manifest.has_capability(capability) {
            return Err(PluginError::MissingCapability(format!(
                "plugin `{plugin_id}` does not declare capability `{}`",
                capability.as_str()
            )));
        }
        Ok(plugin)
    }
}

fn build_plugin_summary(
    manifest: &PluginManifest,
    persisted: Option<&PluginPersistedState>,
    removable: bool,
) -> PluginSummary {
    let effective = resolve_effective_config(manifest, persisted);
    PluginSummary {
        id: manifest.id.clone(),
        name: manifest.name.clone(),
        version: manifest.version.clone(),
        description: manifest.description.clone(),
        author: manifest.author.clone(),
        homepage: manifest.homepage.clone(),
        repository: manifest.repository.clone(),
        min_melo_version: manifest.min_melo_version.clone(),
        capabilities: manifest.capabilities.clone(),
        allowed_domains: manifest.permissions.domains.clone(),
        enabled: persisted.is_none_or(|s| s.enabled),
        priority: persisted.map_or(DEFAULT_PLUGIN_PRIORITY, |s| s.priority),
        config_schema: manifest.config_schema.clone(),
        config_values: effective.masked_values,
        configured_secret_keys: effective.configured_secret_keys,
        removable,
    }
}

fn scan_plugin_dirs(dirs: &[PathBuf], http_policy: &HttpBridgePolicy) -> RegistryInner {
    let mut plugins = HashMap::new();
    let mut plugin_dirs_by_id = HashMap::new();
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
            .filter(|path| {
                // 跳过安装期间的隐藏临时目录（`.staging-*` / `.backup-*`）
                path.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|name| !name.starts_with('.'))
            })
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
                    plugin_dirs_by_id.insert(id.clone(), plugin_dir);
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

    RegistryInner {
        plugins,
        plugin_dirs_by_id,
        ordered_ids,
        report,
    }
}

/// 从配置构造沙盒预算。
fn budget_from_settings(settings: &PluginSettings) -> SandboxBudget {
    SandboxBudget {
        max_memory_bytes: settings.max_memory_bytes.max(1024 * 1024),
        max_stack_bytes: settings.max_stack_bytes.max(64 * 1024),
        timeout_ms: settings.timeout_ms.max(100),
    }
}

/// 从单个插件目录读取 `manifest.json` 与入口 JS 文件。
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
