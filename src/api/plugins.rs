use std::collections::BTreeMap;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::api::error::ApiError;
use crate::api::response::ApiResponse;
use crate::daemon::app::AppState;
use crate::domain::plugin::{
    CachedPluginStream, ImportPluginTrackRequest, ImportPluginTrackResponse, LyricsSearchRequest,
    LyricsSearchResponse, MetadataScrapeRequest, MetadataScrapeResponse, PlaylistImportRequest,
    PlaylistImportResponse, PluginError, PluginLoadReport, PluginMediaManager, PluginSummary,
    ScrapeApplyRequest, ScrapeApplyResponse, ScrapeBatchCandidatesRequest,
    ScrapeBatchCandidatesResponse, ScrapeBatchPreviewRequest, ScrapeBatchPreviewResponse,
    ScrapeResolveRequest, ScrapeResolveResponse, ScrapeSearchRequest, ScrapeSearchResponse,
    StreamResolveRequest, TrackSearchRequest, TrackSearchResponse, scrape,
};

/// 已加载插件摘要与加载报告响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PluginListResponse {
    /// 已加载且通过校验的插件摘要列表（已合并运行态并按优先级排序）。
    pub plugins: Vec<PluginSummary>,
    /// 最近一次加载成功与失败明细。
    pub report: PluginLoadReport,
}

/// 更新插件启停状态、聚合优先级与声明式表单配置请求体。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct UpdatePluginStateApiRequest {
    /// 可选启停开关。
    #[serde(default)]
    pub enabled: Option<bool>,
    /// 可选聚合优先级（数值越小越优先）。
    #[serde(default)]
    pub priority: Option<i32>,
    /// 可选表单配置补丁（`secret` 字段传 `null` 或省略保留原值，传空串 `""` 清空）。
    #[serde(default)]
    pub config: Option<BTreeMap<String, serde_json::Value>>,
}

/// 卸载插件成功响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UninstallPluginResponse {
    /// 已卸载的插件 ID。
    pub plugin_id: String,
    /// 是否已完成移除与状态清理。
    pub removed: bool,
}

/// 插件音源搜索 HTTP 请求体。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PluginSearchTracksApiRequest {
    /// 可选指定插件 ID；留空时聚合所有已加载 `source` 插件。
    #[serde(default)]
    pub plugin_id: Option<String>,
    /// 搜索关键字。
    pub query: String,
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

/// 插件歌词搜索 HTTP 请求体。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PluginSearchLyricsApiRequest {
    /// 可选指定歌词插件 ID。
    #[serde(default)]
    pub plugin_id: Option<String>,
    /// 曲目标题。
    pub title: String,
    /// 可选艺人名。
    #[serde(default)]
    pub artist: Option<String>,
    /// 可选专辑名。
    #[serde(default)]
    pub album: Option<String>,
    /// 可选曲目时长（秒）。
    #[serde(default)]
    pub duration_seconds: Option<f64>,
    /// 可选平台外部曲目 ID（用于两阶段精准查词）。
    #[serde(default)]
    pub external_id: Option<String>,
    /// 是否优先返回逐字歌词。
    #[serde(default)]
    pub prefer_verbatim: Option<bool>,
}

/// 插件元数据/封面刮削 HTTP 请求体。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PluginScrapeMetadataApiRequest {
    /// 可选指定刮削插件 ID。
    #[serde(default)]
    pub plugin_id: Option<String>,
    /// 曲目标题。
    pub title: String,
    /// 可选艺人名。
    #[serde(default)]
    pub artist: Option<String>,
    /// 可选专辑名。
    #[serde(default)]
    pub album: Option<String>,
    /// 可选文件名提示。
    #[serde(default)]
    pub file_name_hint: Option<String>,
}

/// 插件歌单导入 HTTP 请求体。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PluginImportPlaylistApiRequest {
    /// 目标歌单导入插件 ID。
    pub plugin_id: String,
    /// 外部歌单链接或 ID。
    pub url_or_id: String,
}

/// 插件在线音频流缓存 HTTP 请求体。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PluginCacheStreamApiRequest {
    /// 音源插件 ID。
    pub plugin_id: String,
    /// 插件曲目 ID。
    pub track_id: String,
    /// 期望音质。
    #[serde(default)]
    pub preferred_quality: Option<String>,
}

/// 将插件子系统错误映射为标准 HTTP `ApiError`。
///
/// # 参数
/// - `err`：`PluginError`
///
/// # 返回值
/// - `ApiError`：带合理状态码与错误码的 API 错误
fn map_plugin_error(err: PluginError) -> ApiError {
    match err {
        PluginError::Busy => ApiError {
            status: StatusCode::SERVICE_UNAVAILABLE,
            code: 1503,
            msg: "plugin_runtime_busy".into(),
            data: None,
        },
        PluginError::NotFound(msg) => ApiError::not_found(format!("plugin_not_found: {msg}")),
        PluginError::Permission(msg) => ApiError {
            status: StatusCode::FORBIDDEN,
            code: 1403,
            msg: format!("plugin_permission_denied: {msg}"),
            data: None,
        },
        PluginError::Timeout(ms) => ApiError {
            status: StatusCode::GATEWAY_TIMEOUT,
            code: 1504,
            msg: format!("plugin_timeout_after_{ms}ms"),
            data: None,
        },
        PluginError::MissingCapability(msg)
        | PluginError::Manifest(msg)
        | PluginError::Contract(msg) => ApiError::invalid_request(msg),
        other => ApiError {
            status: StatusCode::BAD_GATEWAY,
            code: 1502,
            msg: other.to_string(),
            data: None,
        },
    }
}

/// 列出已加载的 `rquickjs` 插件摘要与加载报告。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Result<Json<ApiResponse<PluginListResponse>>, ApiError>`：插件清单响应
#[utoipa::path(
    get,
    path = "/api/plugins",
    responses(
        (status = 200, description = "已加载插件摘要与加载报告", body = crate::api::response::ApiResponse<PluginListResponse>)
    )
)]
pub async fn list_plugins(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<PluginListResponse>>, ApiError> {
    let plugins = state
        .plugins
        .list_plugins_with_state()
        .await
        .map_err(map_plugin_error)?;
    Ok(Json(ApiResponse::ok(PluginListResponse {
        plugins,
        report: state.plugins.load_report(),
    })))
}

/// 更新指定插件的启停状态、聚合优先级或声明式配置表单。
///
/// # 参数
/// - `state`：应用状态
/// - `plugin_id`：路径中的插件 ID
/// - `req`：运行态与配置补丁
///
/// # 返回值
/// - `Result<Json<ApiResponse<PluginSummary>>, ApiError>`：更新后的脱敏插件摘要
#[utoipa::path(
    put,
    path = "/api/plugins/{id}/state",
    params(
        ("id" = String, Path, description = "插件唯一 ID")
    ),
    request_body = UpdatePluginStateApiRequest,
    responses(
        (status = 200, description = "更新后的插件摘要（secret 已脱敏）", body = crate::api::response::ApiResponse<PluginSummary>)
    )
)]
pub async fn update_plugin_state(
    State(state): State<AppState>,
    Path(plugin_id): Path<String>,
    Json(req): Json<UpdatePluginStateApiRequest>,
) -> Result<Json<ApiResponse<PluginSummary>>, ApiError> {
    let updated = state
        .plugins
        .update_plugin_state(&plugin_id, req.enabled, req.priority, req.config.as_ref())
        .await
        .map_err(map_plugin_error)?;
    Ok(Json(ApiResponse::ok(updated)))
}

/// 热重载全部插件目录（免重启生效新安装或手工编辑的插件）。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Result<Json<ApiResponse<PluginListResponse>>, ApiError>`：重载后的插件清单与加载报告
#[utoipa::path(
    post,
    path = "/api/plugins/reload",
    responses(
        (status = 200, description = "热重载后的插件列表与加载报告", body = crate::api::response::ApiResponse<PluginListResponse>)
    )
)]
pub async fn reload_plugins(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<PluginListResponse>>, ApiError> {
    let report = state.plugins.reload();
    let plugins = state
        .plugins
        .list_plugins_with_state()
        .await
        .map_err(map_plugin_error)?;
    Ok(Json(ApiResponse::ok(PluginListResponse {
        plugins,
        report,
    })))
}

/// 上传并安装 `.zip` 插件包（预校验 `manifest.json`、禁路径穿越与符号链接、原子落盘并自动热重载）。
///
/// # 参数
/// - `state`：应用状态
/// - `body`：原始 `.zip` 二进制请求体（上限 16 MiB）
///
/// # 返回值
/// - `Result<Json<ApiResponse<PluginSummary>>, ApiError>`：安装完成后的插件摘要
#[utoipa::path(
    post,
    path = "/api/plugins/install",
    request_body(content = Vec<u8>, content_type = "application/zip", description = "插件 .zip 压缩包二进制字节"),
    responses(
        (status = 200, description = "安装并热重载成功的插件摘要", body = crate::api::response::ApiResponse<PluginSummary>)
    )
)]
pub async fn install_plugin_zip(
    State(state): State<AppState>,
    body: Bytes,
) -> Result<Json<ApiResponse<PluginSummary>>, ApiError> {
    let installed = state
        .plugins
        .install_zip_bytes(&body)
        .await
        .map_err(map_plugin_error)?;
    Ok(Json(ApiResponse::ok(installed)))
}

/// 卸载指定插件：移除受管插件目录、清理运行态与 KV 缓存并热重载。
///
/// # 参数
/// - `state`：应用状态
/// - `plugin_id`：待卸载的插件 ID
///
/// # 返回值
/// - `Result<Json<ApiResponse<UninstallPluginResponse>>, ApiError>`：卸载确认结果
#[utoipa::path(
    delete,
    path = "/api/plugins/{id}",
    params(
        ("id" = String, Path, description = "待卸载的插件唯一 ID")
    ),
    responses(
        (status = 200, description = "插件已卸载", body = crate::api::response::ApiResponse<UninstallPluginResponse>)
    )
)]
pub async fn uninstall_plugin(
    State(state): State<AppState>,
    Path(plugin_id): Path<String>,
) -> Result<Json<ApiResponse<UninstallPluginResponse>>, ApiError> {
    state
        .plugins
        .uninstall_plugin(&plugin_id)
        .await
        .map_err(map_plugin_error)?;
    Ok(Json(ApiResponse::ok(UninstallPluginResponse {
        plugin_id,
        removed: true,
    })))
}

/// 通过 `source` 扩展点插件搜索在线曲目。
///
/// # 参数
/// - `state`：应用状态
/// - `req`：搜索参数
///
/// # 返回值
/// - `Result<Json<ApiResponse<TrackSearchResponse>>, ApiError>`：搜索结果
#[utoipa::path(
    post,
    path = "/api/plugins/search",
    request_body = PluginSearchTracksApiRequest,
    responses(
        (status = 200, description = "插件音源搜索结果", body = crate::api::response::ApiResponse<TrackSearchResponse>)
    )
)]
pub async fn search_tracks(
    State(state): State<AppState>,
    Json(req): Json<PluginSearchTracksApiRequest>,
) -> Result<Json<ApiResponse<TrackSearchResponse>>, ApiError> {
    if req.query.trim().is_empty() {
        return Err(ApiError::invalid_request("query_is_required"));
    }
    let resp = state
        .plugins
        .search_tracks(
            req.plugin_id.as_deref(),
            &TrackSearchRequest {
                query: req.query,
                artist: req.artist,
                album: req.album,
                limit: req.limit,
            },
        )
        .await
        .map_err(map_plugin_error)?;
    Ok(Json(ApiResponse::ok(resp)))
}

/// 通过 `lyrics` 扩展点插件搜索歌词候选。
///
/// # 参数
/// - `state`：应用状态
/// - `req`：歌词查询参数
///
/// # 返回值
/// - `Result<Json<ApiResponse<LyricsSearchResponse>>, ApiError>`：歌词候选列表
#[utoipa::path(
    post,
    path = "/api/plugins/lyrics",
    request_body = PluginSearchLyricsApiRequest,
    responses(
        (status = 200, description = "插件歌词搜索候选", body = crate::api::response::ApiResponse<LyricsSearchResponse>)
    )
)]
pub async fn search_lyrics(
    State(state): State<AppState>,
    Json(req): Json<PluginSearchLyricsApiRequest>,
) -> Result<Json<ApiResponse<LyricsSearchResponse>>, ApiError> {
    if req.title.trim().is_empty() {
        return Err(ApiError::invalid_request("title_is_required"));
    }
    let resp = state
        .plugins
        .search_lyrics(
            req.plugin_id.as_deref(),
            &LyricsSearchRequest {
                title: req.title,
                artist: req.artist,
                album: req.album,
                duration_seconds: req.duration_seconds,
                external_id: req.external_id,
                prefer_verbatim: req.prefer_verbatim,
            },
        )
        .await
        .map_err(map_plugin_error)?;
    Ok(Json(ApiResponse::ok(resp)))
}

/// 通过 `metadata` 扩展点插件刮削元数据与专辑封面。
///
/// # 参数
/// - `state`：应用状态
/// - `req`：刮削参数
///
/// # 返回值
/// - `Result<Json<ApiResponse<MetadataScrapeResponse>>, ApiError>`：元数据候选列表
#[utoipa::path(
    post,
    path = "/api/plugins/metadata",
    request_body = PluginScrapeMetadataApiRequest,
    responses(
        (status = 200, description = "插件元数据刮削候选", body = crate::api::response::ApiResponse<MetadataScrapeResponse>)
    )
)]
pub async fn scrape_metadata(
    State(state): State<AppState>,
    Json(req): Json<PluginScrapeMetadataApiRequest>,
) -> Result<Json<ApiResponse<MetadataScrapeResponse>>, ApiError> {
    if req.title.trim().is_empty() {
        return Err(ApiError::invalid_request("title_is_required"));
    }
    let resp = state
        .plugins
        .scrape_metadata(
            req.plugin_id.as_deref(),
            &MetadataScrapeRequest {
                title: req.title,
                artist: req.artist,
                album: req.album,
                file_name_hint: req.file_name_hint,
            },
        )
        .await
        .map_err(map_plugin_error)?;
    Ok(Json(ApiResponse::ok(resp)))
}

/// 通过 `playlist_import` 扩展点插件导入外部歌单曲目列表。
///
/// # 参数
/// - `state`：应用状态
/// - `req`：外部歌单链接/ID 请求
///
/// # 返回值
/// - `Result<Json<ApiResponse<PlaylistImportResponse>>, ApiError>`：导入的歌单数据
#[utoipa::path(
    post,
    path = "/api/plugins/playlist/import",
    request_body = PluginImportPlaylistApiRequest,
    responses(
        (status = 200, description = "导入的外部歌单与曲目列表", body = crate::api::response::ApiResponse<PlaylistImportResponse>)
    )
)]
pub async fn import_playlist(
    State(state): State<AppState>,
    Json(req): Json<PluginImportPlaylistApiRequest>,
) -> Result<Json<ApiResponse<PlaylistImportResponse>>, ApiError> {
    if req.url_or_id.trim().is_empty() {
        return Err(ApiError::invalid_request("url_or_id_is_required"));
    }
    let resp = state
        .plugins
        .import_playlist(
            &req.plugin_id,
            &PlaylistImportRequest {
                url_or_id: req.url_or_id,
            },
        )
        .await
        .map_err(map_plugin_error)?;
    Ok(Json(ApiResponse::ok(resp)))
}

/// 解析在线音源并缓存到本地流缓存目录（供边下边播与重复播放复用）。
///
/// # 参数
/// - `state`：应用状态
/// - `req`：流缓存请求
///
/// # 返回值
/// - `Result<Json<ApiResponse<CachedPluginStream>>, ApiError>`：本地缓存路径与流信息
#[utoipa::path(
    post,
    path = "/api/plugins/stream/cache",
    request_body = PluginCacheStreamApiRequest,
    responses(
        (status = 200, description = "已缓存的本地可播放路径", body = crate::api::response::ApiResponse<CachedPluginStream>)
    )
)]
pub async fn cache_stream(
    State(state): State<AppState>,
    Json(req): Json<PluginCacheStreamApiRequest>,
) -> Result<Json<ApiResponse<CachedPluginStream>>, ApiError> {
    let manager = PluginMediaManager::new((*state.plugins).clone(), state.settings.clone());
    let cached = manager
        .cache_stream(
            &req.plugin_id,
            &StreamResolveRequest {
                track_id: req.track_id,
                preferred_quality: req.preferred_quality,
            },
        )
        .await
        .map_err(map_plugin_error)?;
    Ok(Json(ApiResponse::ok(cached)))
}

/// **一键收入本地曲库**：下载最高可用原音质音频，联动刮削与歌词插件，使用 `lofty`
/// 原子内嵌元数据、封面与带时间轴 LRC 歌词后落盘并扫描入库。
///
/// # 参数
/// - `state`：应用状态
/// - `req`：一键入库请求体
///
/// # 返回值
/// - `Result<Json<ApiResponse<ImportPluginTrackResponse>>, ApiError>`：落盘文件路径与入库歌曲记录
#[utoipa::path(
    post,
    path = "/api/plugins/import",
    request_body = ImportPluginTrackRequest,
    responses(
        (status = 200, description = "已内嵌标签并收入本地曲库的歌曲结果", body = crate::api::response::ApiResponse<ImportPluginTrackResponse>)
    )
)]
pub async fn import_track_to_library(
    State(state): State<AppState>,
    Json(req): Json<ImportPluginTrackRequest>,
) -> Result<Json<ApiResponse<ImportPluginTrackResponse>>, ApiError> {
    let manager = PluginMediaManager::new((*state.plugins).clone(), state.settings.clone());
    let imported = manager
        .import_to_library(&req, &state.library)
        .await
        .map_err(map_plugin_error)?;
    Ok(Json(ApiResponse::ok(imported)))
}

/// 一站式多源元数据聚合搜索（并发调度全部或指定已启用 `metadata` 插件并按归一化匹配置信度排序）。
///
/// # 参数
/// - `state`：应用状态
/// - `req`：聚合搜索条件
///
/// # 返回值
/// - `Result<Json<ApiResponse<ScrapeSearchResponse>>, ApiError>`：排序后的聚合候选与单源错误明细
#[utoipa::path(
    post,
    path = "/api/plugins/scrape/search",
    request_body = ScrapeSearchRequest,
    responses(
        (status = 200, description = "聚合元数据搜索结果", body = crate::api::response::ApiResponse<ScrapeSearchResponse>)
    )
)]
pub async fn scrape_search(
    State(state): State<AppState>,
    Json(req): Json<ScrapeSearchRequest>,
) -> Result<Json<ApiResponse<ScrapeSearchResponse>>, ApiError> {
    if req.title.trim().is_empty() {
        return Err(ApiError::invalid_request("title_is_required"));
    }
    let resp = scrape::scrape_search(&state.plugins, &req)
        .await
        .map_err(map_plugin_error)?;
    Ok(Json(ApiResponse::ok(resp)))
}

/// 两阶段解析选中元数据候选：优先同源 `external_id` 拉取精准逐字歌词，并经白名单代理抓取封面预览与分辨率。
///
/// # 参数
/// - `state`：应用状态
/// - `req`：解析请求
///
/// # 返回值
/// - `Result<Json<ApiResponse<ScrapeResolveResponse>>, ApiError>`：歌词候选与跨域安全封面预览
#[utoipa::path(
    post,
    path = "/api/plugins/scrape/resolve",
    request_body = ScrapeResolveRequest,
    responses(
        (status = 200, description = "两阶段歌词与封面预览解析结果", body = crate::api::response::ApiResponse<ScrapeResolveResponse>)
    )
)]
pub async fn scrape_resolve(
    State(state): State<AppState>,
    Json(req): Json<ScrapeResolveRequest>,
) -> Result<Json<ApiResponse<ScrapeResolveResponse>>, ApiError> {
    if req.plugin_id.trim().is_empty() || req.title.trim().is_empty() {
        return Err(ApiError::invalid_request(
            "plugin_id_and_title_are_required",
        ));
    }
    let resp = scrape::scrape_resolve(&state.plugins, &req)
        .await
        .map_err(map_plugin_error)?;
    Ok(Json(ApiResponse::ok(resp)))
}

/// 将选定的元数据字段、高清封面与歌词按 `only_empty` / `overwrite` 模式安全写回目标曲目。
///
/// # 参数
/// - `state`：应用状态
/// - `req`：写回请求体
///
/// # 返回值
/// - `Result<Json<ApiResponse<ScrapeApplyResponse>>, ApiError>`：写回与跳过字段摘要
#[utoipa::path(
    post,
    path = "/api/plugins/scrape/apply",
    request_body = ScrapeApplyRequest,
    responses(
        (status = 200, description = "刮削写回结果摘要", body = crate::api::response::ApiResponse<ScrapeApplyResponse>)
    )
)]
pub async fn scrape_apply(
    State(state): State<AppState>,
    Json(req): Json<ScrapeApplyRequest>,
) -> Result<Json<ApiResponse<ScrapeApplyResponse>>, ApiError> {
    let resp = scrape::scrape_apply(&state.library, &state.plugins, &req).await?;
    let _ = crate::daemon::auto_scrape::mark_song_manually_locked(
        state.library.settings(),
        req.song_id,
    )
    .await;
    Ok(Json(ApiResponse::ok(resp)))
}

/// 扫描曲库中缺失封面、歌词或核心标签的曲目，供批量补全工作台筛选勾选。
///
/// # 参数
/// - `state`：应用状态
/// - `req`：缺失项筛选参数
///
/// # 返回值
/// - `Result<Json<ApiResponse<ScrapeBatchCandidatesResponse>>, ApiError>`：候选曲目列表与总数
#[utoipa::path(
    post,
    path = "/api/plugins/scrape/batch/candidates",
    request_body = ScrapeBatchCandidatesRequest,
    responses(
        (status = 200, description = "缺失元数据/封面/歌词曲目列表", body = crate::api::response::ApiResponse<ScrapeBatchCandidatesResponse>)
    )
)]
pub async fn scrape_batch_candidates(
    State(state): State<AppState>,
    Json(req): Json<ScrapeBatchCandidatesRequest>,
) -> Result<Json<ApiResponse<ScrapeBatchCandidatesResponse>>, ApiError> {
    let resp = scrape::scrape_batch_candidates(&state.settings, &req).await?;
    Ok(Json(ApiResponse::ok(resp)))
}

/// 对勾选的缺失曲目执行限速并发匹配，返回每首歌的 `only_empty` Diff 预览。
///
/// # 参数
/// - `state`：应用状态
/// - `req`：批量预览请求（单批最多 50 首）
///
/// # 返回值
/// - `Result<Json<ApiResponse<ScrapeBatchPreviewResponse>>, ApiError>`：逐曲 Diff 预览
#[utoipa::path(
    post,
    path = "/api/plugins/scrape/batch/preview",
    request_body = ScrapeBatchPreviewRequest,
    responses(
        (status = 200, description = "批量刮削 Diff 预览结果", body = crate::api::response::ApiResponse<ScrapeBatchPreviewResponse>)
    )
)]
pub async fn scrape_batch_preview(
    State(state): State<AppState>,
    Json(req): Json<ScrapeBatchPreviewRequest>,
) -> Result<Json<ApiResponse<ScrapeBatchPreviewResponse>>, ApiError> {
    if req.song_ids.is_empty() {
        return Err(ApiError::invalid_request("song_ids_is_required"));
    }
    let resp = scrape::scrape_batch_preview(&state.library, &state.plugins, &req).await?;
    Ok(Json(ApiResponse::ok(resp)))
}
