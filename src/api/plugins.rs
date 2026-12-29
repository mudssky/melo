use axum::Json;
use axum::extract::State;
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
    StreamResolveRequest, TrackSearchRequest, TrackSearchResponse,
};

/// 已加载插件摘要与加载报告响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PluginListResponse {
    /// 已加载且通过校验的插件摘要列表。
    pub plugins: Vec<PluginSummary>,
    /// 启动期加载成功与失败明细。
    pub report: PluginLoadReport,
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
        PluginError::NotFound(msg) => ApiError {
            status: StatusCode::NOT_FOUND,
            code: 1404,
            msg: format!("plugin_not_found: {msg}"),
            data: None,
        },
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
        PluginError::MissingCapability(msg) => ApiError::invalid_request(msg),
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
    Ok(Json(ApiResponse::ok(PluginListResponse {
        plugins: state.plugins.list_plugins(),
        report: state.plugins.load_report().clone(),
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
