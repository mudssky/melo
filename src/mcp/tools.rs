//! 基于官方 `rmcp` SDK 的 10 个高内聚意图工具集（`MeloMcpServer`）。
//!
//! 设计原则（遵循 `agent-surface-design`）：
//! - 不按 REST 路由 1:1 铺平，而是收敛为 10 个高内聚意图工具；
//! - 所有业务均通过 `ApiClient` 调用运行中的 daemon（自动继承本机免登或 `MELO_API_TOKEN` Bearer 鉴权）；
//! - 工具描述明确标注是否触发 daemon 侧出声（`starts_server_audio`），避免 Agent 误发声。

use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig};
use rmcp::{ErrorData as McpError, ServerHandler, schemars, tool, tool_handler, tool_router};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::api::queue::{QueueAddRequest, QueueInsertRequest};
use crate::cli::client::ApiClient;
use crate::cli::observe::{ObservedDaemon, observe_read_only_daemon};
use crate::core::error::{MeloError, MeloResult};
use crate::domain::plugin::PluginTrack;

/// v2 MCP 暴露的 10 个高内聚工具名清单（供测试与文档校验）。
pub const V2_MCP_TOOL_NAMES: &[&str] = &[
    "melo_status",
    "melo_library_search",
    "melo_playback_control",
    "melo_queue_manage",
    "melo_playlist_manage",
    "melo_track_inspect",
    "melo_track_update_tags",
    "melo_audio_output",
    "melo_plugin_discover",
    "melo_plugin_import_track",
];

/// `melo_status` 参数。
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct StatusToolInput {
    /// 是否同时返回音频输出引擎详情（采样率/位深/独占状态），默认 true。
    #[serde(default = "default_true")]
    pub include_audio: bool,
    /// 是否同时返回后台任务快照，默认 false。
    #[serde(default)]
    pub include_tasks: bool,
}

/// `melo_library_search` 参数。
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct LibrarySearchToolInput {
    /// 操作类型：`search`（关键词检索，默认） / `list`（分页浏览） / `stats`（曲库统计） / `scan`（触发目录扫描）。
    #[serde(default = "default_search_action")]
    pub action: String,
    /// 检索关键字（`action=search` 时生效）。
    #[serde(default)]
    pub query: Option<String>,
    /// 分页页码（默认 1）。
    #[serde(default)]
    pub page: Option<u64>,
    /// 每页条数（默认 20）。
    #[serde(default)]
    pub page_size: Option<u64>,
    /// 待扫描的目录/文件路径列表（`action=scan` 时必填）。
    #[serde(default)]
    pub paths: Vec<String>,
}

/// `melo_playback_control` 参数。
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PlaybackControlToolInput {
    /// 播控动作：`play` / `pause` / `toggle` / `stop` / `next` / `prev` / `skip_next` / `skip_prev` / `seek` / `volume` / `mute` / `unmute` / `mode`。
    /// 注意：`skip_next` 与 `skip_prev` 仅切索引不触发服务端出声（`starts_server_audio=false`）。
    pub action: String,
    /// 跳转位置（秒，`action=seek` 时必填）。
    #[serde(default)]
    pub position_seconds: Option<f64>,
    /// 音量 0..=100（`action=volume` 时必填）。
    #[serde(default)]
    pub volume: Option<u8>,
    /// 循环模式：`off` / `all` / `one`（`action=mode` 时可选）。
    #[serde(default)]
    pub repeat: Option<String>,
    /// 随机播放开关（`action=mode` 时可选）。
    #[serde(default)]
    pub shuffle: Option<bool>,
}

/// `melo_queue_manage` 参数。
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct QueueManageToolInput {
    /// 队列动作：`show` / `add` / `insert` / `play_index` / `select_index` / `remove` / `move` / `clear`。
    /// 注意：`select_index` 仅改当前曲目索引，不启动服务端出声（`starts_server_audio=false`）。
    pub action: String,
    /// 待入队的歌曲 ID 列表（`add` / `insert`）。
    #[serde(default)]
    pub song_ids: Vec<i64>,
    /// 目标索引（`play_index` / `select_index` / `remove` / `insert`）。
    #[serde(default)]
    pub index: Option<usize>,
    /// 移动源索引（`move`）。
    #[serde(default)]
    pub from: Option<usize>,
    /// 移动目标索引（`move`）。
    #[serde(default)]
    pub to: Option<usize>,
}

/// `melo_playlist_manage` 参数。
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PlaylistManageToolInput {
    /// 歌单动作：`list` / `show` / `create` / `rename` / `delete` / `add_songs` / `remove_songs` / `load` / `sync`。
    pub action: String,
    /// 歌单名称（除 `list` / `sync` 外必填）。
    #[serde(default)]
    pub name: Option<String>,
    /// 新歌单名称（`rename` 时必填）。
    #[serde(default)]
    pub new_name: Option<String>,
    /// 保留兼容旧客户端；智能歌单只能从配置创建，传入此参数将明确报错。
    #[serde(default)]
    pub query: Option<String>,
    /// 歌曲 ID 列表（`add_songs` / `remove_songs`）。
    #[serde(default)]
    pub song_ids: Vec<i64>,
    /// 加载歌单后是否立即播放（`load` 时默认 false，即静默载入队列）。
    #[serde(default)]
    pub autoplay: bool,
}

/// `melo_track_inspect` 参数。
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct TrackInspectToolInput {
    /// 目标歌曲 ID。
    pub song_id: i64,
    /// 是否强制刷新内嵌内容/歌词缓存，默认 false。
    #[serde(default)]
    pub refresh: bool,
    /// 是否附带结构化时间轴歌词，默认 true。
    #[serde(default = "default_true")]
    pub include_lyrics: bool,
}

/// `melo_track_update_tags` 参数。
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct TrackUpdateTagsToolInput {
    /// 目标歌曲 ID。
    pub song_id: i64,
    /// 新歌曲标题（可选）。
    #[serde(default)]
    pub title: Option<String>,
    /// 新艺人名（可选）。
    #[serde(default)]
    pub artist: Option<String>,
    /// 新专辑名（可选）。
    #[serde(default)]
    pub album: Option<String>,
    /// 新流派（可选）。
    #[serde(default)]
    pub genre: Option<String>,
    /// 新曲目号（可选）。
    #[serde(default)]
    pub track_no: Option<u32>,
    /// 新碟片号（可选）。
    #[serde(default)]
    pub disc_no: Option<u32>,
    /// 新歌词文本（支持 `[mm:ss.xx]` 时间轴 LRC 或纯文本，可选）。
    #[serde(default)]
    pub lyrics: Option<String>,
}

/// `melo_audio_output` 参数。
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct AudioOutputToolInput {
    /// 动作：`status`（默认，查询状态与设备列表） / `configure`（切换独占模式或输出设备）。
    #[serde(default = "default_status_action")]
    pub action: String,
    /// 是否开启独占 / Bit-Perfect 输出模式（`action=configure` 时可选）。
    #[serde(default)]
    pub exclusive_mode: Option<bool>,
    /// 目标输出设备名/ID；空字符串表示恢复系统默认（`action=configure` 时可选）。
    #[serde(default)]
    pub output_device: Option<String>,
}

/// `melo_plugin_discover` 参数。
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct PluginDiscoverToolInput {
    /// 动作：`list`（已加载插件摘要，默认） / `search_tracks` / `search_lyrics` / `scrape_metadata` / `import_playlist`。
    #[serde(default = "default_list_action")]
    pub action: String,
    /// 可选指定插件 ID（`import_playlist` 必填）。
    #[serde(default)]
    pub plugin_id: Option<String>,
    /// 搜索关键字 / 曲目标题 / 外部歌单链接或 ID。
    #[serde(default)]
    pub query: Option<String>,
    /// 可选艺人过滤。
    #[serde(default)]
    pub artist: Option<String>,
    /// 可选专辑过滤。
    #[serde(default)]
    pub album: Option<String>,
    /// 返回条数上限。
    #[serde(default)]
    pub limit: Option<u32>,
}

/// `melo_plugin_import_track` 参数。
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PluginImportTrackToolInput {
    /// 动作：`import_to_library`（默认，下载原音质 + 内嵌标签/封面/LRC + 入库） / `cache_stream`（仅缓存流供试听）。
    #[serde(default = "default_import_action")]
    pub action: String,
    /// 音源插件 ID。
    pub plugin_id: String,
    /// 插件曲目 ID。
    pub track_id: String,
    /// 曲目标题（`import_to_library` 时必填）。
    #[serde(default)]
    pub title: Option<String>,
    /// 艺人名。
    #[serde(default)]
    pub artist: Option<String>,
    /// 专辑名。
    #[serde(default)]
    pub album: Option<String>,
    /// 封面 URL。
    #[serde(default)]
    pub cover_url: Option<String>,
    /// 期望音质（如 `"highest"` / `"lossless"` / `"320k"`）。
    #[serde(default)]
    pub preferred_quality: Option<String>,
    /// 可选指定元数据刮削插件 ID。
    #[serde(default)]
    pub metadata_plugin_id: Option<String>,
    /// 可选指定歌词插件 ID。
    #[serde(default)]
    pub lyrics_plugin_id: Option<String>,
}

/// 返回默认布尔值 `true`。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `bool`：`true`
const fn default_true() -> bool {
    true
}

/// 返回默认搜索动作名。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `String`：`"search"`
fn default_search_action() -> String {
    "search".to_string()
}

/// 返回默认状态动作名。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `String`：`"status"`
fn default_status_action() -> String {
    "status".to_string()
}

/// 返回默认列表动作名。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `String`：`"list"`
fn default_list_action() -> String {
    "list".to_string()
}

/// 返回默认一键入库动作名。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `String`：`"import_to_library"`
fn default_import_action() -> String {
    "import_to_library".to_string()
}

/// 基于官方 `rmcp` 的 Melo MCP 服务端（stdio 与 daemon Streamable HTTP 共用同一套工具实现）。
#[derive(Clone)]
pub struct MeloMcpServer {
    tool_router: ToolRouter<Self>,
    /// 可选固定客户端（daemon 内置 HTTP `/mcp` 传入进程内 `ApiClient`；stdio 模式为 `None` 按需发现）。
    fixed_client: Option<ApiClient>,
}

impl Default for MeloMcpServer {
    /// 构造默认 Melo MCP 服务端实例。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Self`：就绪的 `MeloMcpServer`
    fn default() -> Self {
        Self::new()
    }
}

#[tool_router]
impl MeloMcpServer {
    /// 创建 `MeloMcpServer` 并初始化 10 个高内聚意图工具路由（stdio 模式按需发现 daemon）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Self`：包含完整工具路由的服务实例
    pub fn new() -> Self {
        Self {
            tool_router: Self::tool_router(),
            fixed_client: None,
        }
    }

    /// 使用指定 `ApiClient` 创建 `MeloMcpServer`（供 daemon 内置 HTTP `/mcp` 进程内直调）。
    ///
    /// # 参数
    /// - `client`：预绑定的 API 客户端（通常为 `ApiClient::in_process(...)`）
    ///
    /// # 返回值
    /// - `Self`：绑定指定客户端的完整 MCP 服务实例
    pub fn with_client(client: ApiClient) -> Self {
        Self {
            tool_router: Self::tool_router(),
            fixed_client: Some(client),
        }
    }

    /// 返回当前已注册的所有 MCP 工具定义（供单元测试与契约校验）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Vec<rmcp::model::Tool>`：已注册工具清单
    pub fn registered_tools(&self) -> Vec<rmcp::model::Tool> {
        self.tool_router.list_all()
    }

    /// 解析可用 `ApiClient` 并执行异步工具回调。
    async fn run_with_client<F, Fut>(&self, f: F) -> MeloResult<Value>
    where
        F: FnOnce(ApiClient) -> Fut,
        Fut: std::future::Future<Output = MeloResult<Value>>,
    {
        let client = match &self.fixed_client {
            Some(client) => client.clone(),
            None => resolve_mcp_client().await?,
        };
        f(client).await
    }

    #[tool(
        name = "melo_status",
        description = "查询 Melo daemon 健康、当前播放与队列状态，以及可选的音频引擎规格（采样率/位深/独占模式）与任务快照。starts_server_audio=false."
    )]
    async fn melo_status(
        &self,
        Parameters(input): Parameters<StatusToolInput>,
    ) -> Result<CallToolResult, McpError> {
        let out = self
            .run_with_client(|client| async move {
                let player = client.status().await?;
                let daemon = client.daemon_status().await.ok();
                let audio = if input.include_audio {
                    client.get_json::<Value>("/api/audio/status").await.ok()
                } else {
                    None
                };
                let tasks = if input.include_tasks {
                    client.tasks_current().await.ok()
                } else {
                    None
                };
                Ok(json!({
                    "daemon": daemon,
                    "player": player,
                    "audio": audio,
                    "tasks": tasks,
                }))
            })
            .await;
        Ok(to_tool_result(out))
    }

    #[tool(
        name = "melo_library_search",
        description = "检索、分页浏览、统计或触发扫描本地音乐曲库（action: search | list | stats | scan）。starts_server_audio=false."
    )]
    async fn melo_library_search(
        &self,
        Parameters(input): Parameters<LibrarySearchToolInput>,
    ) -> Result<CallToolResult, McpError> {
        let out = self
            .run_with_client(|client| async move {
                let page = input.page.unwrap_or(1).max(1);
                let page_size = input.page_size.unwrap_or(20).clamp(1, 200);
                let offset = (page - 1)
                    .checked_mul(page_size)
                    .and_then(|n| u32::try_from(n).ok())
                    .ok_or_else(|| MeloError::Message("page out of range".into()))?;
                match input.action.as_str() {
                    "search" => {
                        let q = input.query.unwrap_or_default();
                        let encoded = urlencoding_component(&q);
                        client
                        .get_json::<Value>(&format!(
                            "/api/library/search?query={encoded}&limit={page_size}&offset={offset}"
                        ))
                        .await
                    }
                    "list" => {
                        client
                            .get_json::<Value>(&format!(
                                "/api/library/songs?limit={page_size}&offset={offset}"
                            ))
                            .await
                    }
                    "stats" => client.get_json::<Value>("/api/library/stats").await,
                    "scan" => {
                        if input.paths.is_empty() {
                            return Err(MeloError::Message(
                                "paths is required when action=scan".to_string(),
                            ));
                        }
                        let mut results = Vec::new();
                        for path in input.paths {
                            let body = crate::api::library::LibraryScanRequest { path };
                            results.push(
                                client
                                    .post_json_data::<Value>("/api/library/scan", json!(body))
                                    .await?,
                            );
                        }
                        Ok(json!(results))
                    }
                    other => Err(MeloError::Message(format!(
                        "unsupported library action: {other}"
                    ))),
                }
            })
            .await;
        Ok(to_tool_result(out))
    }

    #[tool(
        name = "melo_playback_control",
        description = "控制播放状态（play/pause/toggle/stop/next/prev/skip_next/skip_prev/seek/volume/mute/unmute/mode）。skip_next/skip_prev 仅切索引不触发服务端出声（starts_server_audio=false）。"
    )]
    async fn melo_playback_control(
        &self,
        Parameters(input): Parameters<PlaybackControlToolInput>,
    ) -> Result<CallToolResult, McpError> {
        let out = self
            .run_with_client(|client| async move {
                let snap = match input.action.as_str() {
                    "play" => client.post_json("/api/player/play").await?,
                    "pause" => client.post_json("/api/player/pause").await?,
                    "toggle" => client.post_json("/api/player/toggle").await?,
                    "stop" => client.post_json("/api/player/stop").await?,
                    "next" => client.post_json("/api/player/next").await?,
                    "prev" => client.post_json("/api/player/prev").await?,
                    "skip_next" => client.skip_next().await?,
                    "skip_prev" => client.skip_prev().await?,
                    "mute" => client.player_mute().await?,
                    "unmute" => client.player_unmute().await?,
                    "volume" => {
                        let v = input.volume.ok_or_else(|| {
                            MeloError::Message("volume (0..=100) is required".to_string())
                        })?;
                        client.player_volume(v.min(100)).await?
                    }
                    "seek" => {
                        let pos = input.position_seconds.ok_or_else(|| {
                            MeloError::Message("position_seconds is required".to_string())
                        })?;
                        client
                            .post_json_with_body(
                                "/api/player/seek",
                                json!({ "target": pos.max(0.0).to_string() }),
                            )
                            .await?
                    }
                    "mode" => {
                        let mut body = serde_json::Map::new();
                        if let Some(repeat) = input.repeat {
                            body.insert("repeat_mode".to_string(), json!(repeat));
                        }
                        if let Some(shuffle) = input.shuffle {
                            body.insert("shuffle_enabled".to_string(), json!(shuffle));
                        }
                        client
                            .post_json_with_body("/api/player/mode", Value::Object(body))
                            .await?
                    }
                    other => {
                        return Err(MeloError::Message(format!(
                            "unsupported playback action: {other}"
                        )));
                    }
                };
                Ok(serde_json::to_value(snap).unwrap_or(Value::Null))
            })
            .await;
        Ok(to_tool_result(out))
    }

    #[tool(
        name = "melo_queue_manage",
        description = "管理播放队列（show/add/insert/play_index/select_index/remove/move/clear）。select_index 仅切换当前索引不触发服务端出声（starts_server_audio=false）。"
    )]
    async fn melo_queue_manage(
        &self,
        Parameters(input): Parameters<QueueManageToolInput>,
    ) -> Result<CallToolResult, McpError> {
        let out = self
            .run_with_client(|client| async move {
                let snap = match input.action.as_str() {
                    "show" => client.queue_show().await?,
                    "clear" => client.queue_clear().await?,
                    "add" => {
                        client
                            .post_json_with_body(
                                "/api/queue/add",
                                json!(QueueAddRequest::Ids {
                                    song_ids: input.song_ids
                                }),
                            )
                            .await?
                    }
                    "insert" => {
                        let index = input.index.unwrap_or(0);
                        client
                            .post_json_with_body(
                                "/api/queue/insert",
                                json!(QueueInsertRequest::Ids {
                                    song_ids: input.song_ids,
                                    index
                                }),
                            )
                            .await?
                    }
                    "play_index" => {
                        let index = input.index.ok_or_else(|| {
                            MeloError::Message("index is required for play_index".to_string())
                        })?;
                        client.queue_play_index(index).await?
                    }
                    "select_index" => {
                        let index = input.index.ok_or_else(|| {
                            MeloError::Message("index is required for select_index".to_string())
                        })?;
                        client.queue_select(index).await?
                    }
                    "remove" => {
                        let index = input.index.ok_or_else(|| {
                            MeloError::Message("index is required for remove".to_string())
                        })?;
                        client.queue_remove(index).await?
                    }
                    "move" => {
                        let from = input.from.ok_or_else(|| {
                            MeloError::Message("from is required for move".to_string())
                        })?;
                        let to = input.to.ok_or_else(|| {
                            MeloError::Message("to is required for move".to_string())
                        })?;
                        client.queue_move(from, to).await?
                    }
                    other => {
                        return Err(MeloError::Message(format!(
                            "unsupported queue action: {other}"
                        )));
                    }
                };
                Ok(serde_json::to_value(snap).unwrap_or(Value::Null))
            })
            .await;
        Ok(to_tool_result(out))
    }

    #[tool(
        name = "melo_playlist_manage",
        description = "维护与加载歌单（list/show/create/rename/delete/add_songs/remove_songs/load/sync）。默认 autoplay=false 静默入队（starts_server_audio=false）。"
    )]
    async fn melo_playlist_manage(
        &self,
        Parameters(input): Parameters<PlaylistManageToolInput>,
    ) -> Result<CallToolResult, McpError> {
        let out = self
            .run_with_client(|client| async move {
                match input.action.as_str() {
                    "list" => client.get_json::<Value>("/api/playlists").await,
                    "sync" => client.post_json_typed::<Value>("/api/playlists/sync").await,
                    "show" => {
                        let name = require_name(input.name)?;
                        client
                            .get_json::<Value>(&format!(
                                "/api/playlists/{}",
                                urlencoding_component(&name)
                            ))
                            .await
                    }
                    "create" => {
                        if input.query.is_some() {
                            return Err(MeloError::Message(
                                "smart_playlist_requires_config".into(),
                            ));
                        }
                        let name = require_name(input.name)?;
                        client
                            .post_json_data::<Value>(
                                "/api/playlists",
                                json!(crate::api::playlist::PlaylistCreateRequest {
                                    name,
                                    description: None
                                }),
                            )
                            .await
                    }
                    "rename" => {
                        let name = require_name(input.name)?;
                        let new_name = input.new_name.ok_or_else(|| {
                            MeloError::Message("new_name is required for rename".to_string())
                        })?;
                        client
                            .post_json_data::<Value>(
                                &format!("/api/playlists/{}/rename", urlencoding_component(&name)),
                                json!({ "name": new_name }),
                            )
                            .await
                    }
                    "delete" => {
                        let name = require_name(input.name)?;
                        client
                            .delete_json::<Value>(&format!(
                                "/api/playlists/{}",
                                urlencoding_component(&name)
                            ))
                            .await
                    }
                    "add_songs" => {
                        let name = require_name(input.name)?;
                        client
                            .post_json_data::<Value>(
                                &format!("/api/playlists/{}/add", urlencoding_component(&name)),
                                json!({ "song_ids": input.song_ids }),
                            )
                            .await
                    }
                    "remove_songs" => {
                        let name = require_name(input.name)?;
                        client
                            .post_json_data::<Value>(
                                &format!("/api/playlists/{}/remove", urlencoding_component(&name)),
                                json!({ "song_ids": input.song_ids }),
                            )
                            .await
                    }
                    "load" => {
                        let name = require_name(input.name)?;
                        client
                            .post_json_typed::<Value>(&format!(
                                "/api/playlists/{}/load?play={}",
                                urlencoding_component(&name),
                                input.autoplay
                            ))
                            .await
                    }
                    other => Err(MeloError::Message(format!(
                        "unsupported playlist action: {other}"
                    ))),
                }
            })
            .await;
        Ok(to_tool_result(out))
    }

    #[tool(
        name = "melo_track_inspect",
        description = "查询单首歌曲详情、内嵌封面/元数据快照与带时间轴歌词，支持按需刷新。starts_server_audio=false."
    )]
    async fn melo_track_inspect(
        &self,
        Parameters(input): Parameters<TrackInspectToolInput>,
    ) -> Result<CallToolResult, McpError> {
        let out = self
            .run_with_client(|client| async move {
                // 刷新先于读取详情，避免同一个结果混用新旧快照；请求的字段失败必须可见。
                let operation = if input.refresh { "refresh" } else { "content" };
                let content = client
                    .get_json::<Value>(&format!(
                        "/api/tracks/{operation}?song_id={}",
                        input.song_id
                    ))
                    .await?;
                let lyrics = if input.include_lyrics {
                    Some(
                        client
                            .get_json::<Value>(&format!(
                                "/api/library/songs/{}/lyrics",
                                input.song_id
                            ))
                            .await?,
                    )
                } else {
                    None
                };
                let detail = client
                    .get_json::<Value>(&format!("/api/library/songs/{}", input.song_id))
                    .await?;
                Ok(json!({
                    "detail": detail,
                    "content": content,
                    "lyrics": lyrics,
                }))
            })
            .await;
        Ok(to_tool_result(out))
    }

    #[tool(
        name = "melo_track_update_tags",
        description = "将标题/艺人/专辑/流派/曲目号或带时间轴 LRC 歌词原子写回音频文件本体并刷新索引（受全局 library.read_only 保护）。starts_server_audio=false."
    )]
    async fn melo_track_update_tags(
        &self,
        Parameters(input): Parameters<TrackUpdateTagsToolInput>,
    ) -> Result<CallToolResult, McpError> {
        let out = self
            .run_with_client(|client| async move {
                client
                    .patch_json_data::<Value>(
                        &format!("/api/library/songs/{}/tags", input.song_id),
                        json!({
                            "title": input.title,
                            "artist": input.artist,
                            "album": input.album,
                            "genre": input.genre,
                            "track_no": input.track_no,
                            "disc_no": input.disc_no,
                            "lyrics": input.lyrics,
                            "strategy": "embedded",
                            "allow_overlay_fallback": false,
                        }),
                    )
                    .await
            })
            .await;
        Ok(to_tool_result(out))
    }

    #[tool(
        name = "melo_audio_output",
        description = "查看本机音频输出设备列表与音频引擎状态，或切换输出设备与独占/Bit-Perfect 模式（action: status | configure）。starts_server_audio=false."
    )]
    async fn melo_audio_output(
        &self,
        Parameters(input): Parameters<AudioOutputToolInput>,
    ) -> Result<CallToolResult, McpError> {
        let out = self
            .run_with_client(|client| async move {
                match input.action.as_str() {
                    "status" => {
                        let devices = client.get_json::<Value>("/api/audio/devices").await?;
                        let status = client.get_json::<Value>("/api/audio/status").await?;
                        Ok(json!({ "status": status, "devices": devices }))
                    }
                    "configure" => {
                        client
                            .post_json_data::<Value>(
                                "/api/audio/config",
                                json!({
                                    "exclusive_mode": input.exclusive_mode,
                                    "output_device": input.output_device,
                                }),
                            )
                            .await
                    }
                    other => Err(MeloError::Message(format!(
                        "unsupported audio output action: {other}"
                    ))),
                }
            })
            .await;
        Ok(to_tool_result(out))
    }

    #[tool(
        name = "melo_plugin_discover",
        description = "查看已加载的 rquickjs 插件，或通过插件搜歌、搜歌词、刮削元数据/封面、导入外部歌单（action: list | search_tracks | search_lyrics | scrape_metadata | import_playlist）。starts_server_audio=false."
    )]
    async fn melo_plugin_discover(
        &self,
        Parameters(input): Parameters<PluginDiscoverToolInput>,
    ) -> Result<CallToolResult, McpError> {
        let out = self
            .run_with_client(|client| async move {
                match input.action.as_str() {
                    "list" => client.get_json::<Value>("/api/plugins").await,
                    "search_tracks" => {
                        let query = input.query.ok_or_else(|| {
                            MeloError::Message("query is required for search_tracks".to_string())
                        })?;
                        client
                            .post_json_data::<Value>(
                                "/api/plugins/search",
                                json!({
                                    "plugin_id": input.plugin_id,
                                    "query": query,
                                    "artist": input.artist,
                                    "album": input.album,
                                    "limit": input.limit,
                                }),
                            )
                            .await
                    }
                    "search_lyrics" => {
                        let title = input.query.ok_or_else(|| {
                            MeloError::Message(
                                "query (track title) is required for search_lyrics".to_string(),
                            )
                        })?;
                        client
                            .post_json_data::<Value>(
                                "/api/plugins/lyrics",
                                json!({
                                    "plugin_id": input.plugin_id,
                                    "title": title,
                                    "artist": input.artist,
                                    "album": input.album,
                                }),
                            )
                            .await
                    }
                    "scrape_metadata" => {
                        let title = input.query.ok_or_else(|| {
                            MeloError::Message(
                                "query (track title) is required for scrape_metadata".to_string(),
                            )
                        })?;
                        client
                            .post_json_data::<Value>(
                                "/api/plugins/metadata",
                                json!({
                                    "plugin_id": input.plugin_id,
                                    "title": title,
                                    "artist": input.artist,
                                    "album": input.album,
                                }),
                            )
                            .await
                    }
                    "import_playlist" => {
                        let plugin_id = input.plugin_id.ok_or_else(|| {
                            MeloError::Message(
                                "plugin_id is required for import_playlist".to_string(),
                            )
                        })?;
                        let url_or_id = input.query.ok_or_else(|| {
                            MeloError::Message("query (playlist url_or_id) is required".to_string())
                        })?;
                        client
                            .post_json_data::<Value>(
                                "/api/plugins/playlist/import",
                                json!({
                                    "plugin_id": plugin_id,
                                    "url_or_id": url_or_id,
                                }),
                            )
                            .await
                    }
                    other => Err(MeloError::Message(format!(
                        "unsupported plugin discover action: {other}"
                    ))),
                }
            })
            .await;
        Ok(to_tool_result(out))
    }

    #[tool(
        name = "melo_plugin_import_track",
        description = "对插件音源执行在线流缓存（cache_stream）或一键收入本地曲库（import_to_library：下载原音质 + 自动内嵌标签/封面/LRC 歌词后入库）。starts_server_audio=false."
    )]
    async fn melo_plugin_import_track(
        &self,
        Parameters(input): Parameters<PluginImportTrackToolInput>,
    ) -> Result<CallToolResult, McpError> {
        let out = self
            .run_with_client(|client| async move {
                match input.action.as_str() {
                    "cache_stream" => {
                        client
                            .post_json_data::<Value>(
                                "/api/plugins/stream/cache",
                                json!({
                                    "plugin_id": input.plugin_id,
                                    "track_id": input.track_id,
                                    "preferred_quality": input.preferred_quality,
                                }),
                            )
                            .await
                    }
                    "import_to_library" => {
                        let title = input.title.ok_or_else(|| {
                            MeloError::Message(
                                "title is required for import_to_library".to_string(),
                            )
                        })?;
                        let track = PluginTrack {
                            id: input.track_id,
                            title,
                            artist: input.artist.unwrap_or_default(),
                            album: input.album.unwrap_or_default(),
                            duration_seconds: None,
                            cover_url: input.cover_url,
                            track_number: None,
                            year: None,
                            genre: None,
                            available_qualities: Vec::new(),
                            plugin_id: Some(input.plugin_id.clone()),
                        };
                        client
                            .post_json_data::<Value>(
                                "/api/plugins/import",
                                json!({
                                    "plugin_id": input.plugin_id,
                                    "track": track,
                                    "preferred_quality": input.preferred_quality,
                                    "metadata_plugin_id": input.metadata_plugin_id,
                                    "lyrics_plugin_id": input.lyrics_plugin_id,
                                }),
                            )
                            .await
                    }
                    other => Err(MeloError::Message(format!(
                        "unsupported plugin import action: {other}"
                    ))),
                }
            })
            .await;
        Ok(to_tool_result(out))
    }
}

#[tool_handler]
impl ServerHandler for MeloMcpServer {
    /// 返回官方 MCP `ServerConfig` 元信息与能力声明。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `ServerConfig`：包含名称、版本、工具能力与使用指引的协议信息
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("melo-mcp", env!("CARGO_PKG_VERSION")))
            .with_instructions(
                "Melo v2 personal music daemon MCP server (10 cohesive intent tools). \
                 Use skip_next/skip_prev or select_index when changing current track silently (starts_server_audio=false).",
            )
    }
}

/// 发现当前可用的 Melo daemon 客户端（优先 `MELO_BASE_URL`，否则读本机 daemon 注册表）。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `MeloResult<ApiClient>`：就绪的 HTTP API 客户端
async fn resolve_mcp_client() -> MeloResult<ApiClient> {
    if let Ok(base_url) = std::env::var("MELO_BASE_URL") {
        let trimmed = base_url.trim();
        if !trimmed.is_empty() {
            return Ok(ApiClient::new(trimmed.to_string()));
        }
    }
    match observe_read_only_daemon().await? {
        ObservedDaemon::Running { base_url, .. } => Ok(ApiClient::new(base_url)),
        ObservedDaemon::Unavailable { reason, hint } => {
            Err(MeloError::Message(format!("{reason} ({hint})")))
        }
    }
}

/// 将业务结果封装为标准 `rmcp::model::CallToolResult`（业务错误走 `is_error = true` 文本返回，避免中断 MCP 会话）。
///
/// # 参数
/// - `result`：业务执行结果
///
/// # 返回值
/// - `CallToolResult`：MCP 工具调用响应
fn to_tool_result(result: MeloResult<Value>) -> CallToolResult {
    match result {
        Ok(value) => {
            let text = serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".to_string());
            CallToolResult::success(vec![ContentBlock::text(text)])
        }
        Err(err) => {
            let payload = json!({
                "ok": false,
                "error": err.to_string(),
            });
            CallToolResult::error(vec![ContentBlock::text(payload.to_string())])
        }
    }
}

/// 校验必填歌单名称非空。
///
/// # 参数
/// - `name`：可选歌单名
///
/// # 返回值
/// - `MeloResult<String>`：非空歌单名
fn require_name(name: Option<String>) -> MeloResult<String> {
    name.filter(|s| !s.trim().is_empty())
        .ok_or_else(|| MeloError::Message("name is required".to_string()))
}

/// 对 URL 路径/查询片段执行百分号编码。
///
/// # 参数
/// - `input`：原始文本
///
/// # 返回值
/// - `String`：安全编码后的 URL 片段
fn urlencoding_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(*byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}
