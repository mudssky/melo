use axum::{
    Json,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::api::error::ApiError;
use crate::api::response::ApiResponse;
use crate::daemon::app::AppState;
use crate::domain::playlist::folder::FolderPlaylistSpec;
use crate::domain::playlist::service::LoadMode;

/// 歌单预览查询参数。
#[derive(Debug, Deserialize, ToSchema)]
pub struct PlaylistPreviewQuery {
    /// 歌单名。
    pub name: String,
}

/// 歌单播放请求。
#[derive(Debug, Deserialize, ToSchema)]
pub struct PlaylistPlayRequest {
    /// 歌单名。
    pub name: String,
    /// 起播索引。
    pub start_index: usize,
}

/// 预览歌曲摘要。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PlaylistPreviewSong {
    /// 歌曲 ID。
    pub id: i64,
    /// 歌曲标题。
    pub title: String,
    /// 艺人名。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    /// 专辑名。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    /// 时长（秒）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_seconds: Option<f64>,
    /// 是否加入「我喜欢的音乐」。
    #[serde(default)]
    pub is_favorite: bool,
    /// 半星评分（`0..=10`）。
    #[serde(default)]
    pub rating: u8,
    /// 加入时间（RFC3339）。
    #[serde(default)]
    pub added_at: String,
    /// 磁盘文件最后修改时间（Unix 秒时间戳）。
    #[serde(default)]
    pub file_mtime: i64,
    /// 相对曲库根路径（若已归属曲库根）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relative_path: Option<String>,
    /// 歌词来源类型。
    #[serde(default)]
    pub lyrics_source_kind: String,
}

/// 歌单预览响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PlaylistPreviewResponse {
    /// 歌单名。
    pub name: String,
    /// 预览歌曲列表。
    pub songs: Vec<PlaylistPreviewSong>,
}

/// 轻量歌单播放命令响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PlaylistPlayCommandResponse {
    /// 提交的来源名。
    pub source_name: String,
    /// 提交的来源类型。
    pub source_kind: String,
    /// 目标歌曲 ID。
    pub target_song_id: i64,
    /// 目标来源内索引。
    pub target_index: usize,
    /// daemon 接收命令后的最新代次。
    pub accepted_generation: u64,
}

/// 统一歌单摘要（static / folder / smart / ephemeral）。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PlaylistSummaryResponse {
    /// 歌单名。
    pub name: String,
    /// 歌单类型。
    pub kind: String,
    /// 歌曲数。
    pub count: usize,
    /// 累计总时长（秒）。
    #[serde(default)]
    pub total_duration_seconds: f64,
    /// 最近更新时间（RFC3339）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// 代表封面曲目 ID 列表（最多 4 个，按封面哈希/专辑去重，供自动 2×2 拼贴）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cover_song_ids: Vec<i64>,
    /// 可选描述。
    pub description: Option<String>,
    /// 当 `kind == "folder"` 时附带目录规则。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_spec: Option<FolderPlaylistSpec>,
    /// 当 `kind == "smart"` 时附带关联的 `SmartQuery` 规则文本。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smart_query: Option<String>,
    /// 自定义封面 Blob SHA-256（前端可用 `/api/playlists/{name}/cover?v=<sha>` 加载）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_blob_sha256: Option<String>,
}

/// 歌单详情响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PlaylistDetailResponse {
    /// 歌单名。
    pub name: String,
    /// 歌单类型。
    pub kind: String,
    /// 歌曲数。
    pub count: usize,
    /// 可选描述。
    pub description: Option<String>,
    /// 当 `kind == "folder"` 时附带目录规则。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_spec: Option<FolderPlaylistSpec>,
    /// 当 `kind == "smart"` 时附带关联的 `SmartQuery` 规则文本。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smart_query: Option<String>,
    /// 自定义封面 Blob SHA-256。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_blob_sha256: Option<String>,
    /// 歌曲预览列表。
    pub songs: Vec<PlaylistPreviewSong>,
}

/// 上传歌单自定义封面请求。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct UploadPlaylistCoverRequest {
    /// 封面图片（支持纯 Base64 或 `data:image/...;base64,...` Data URL，上限 10 MiB）。
    pub cover_base64: String,
    /// 可选 MIME 提示。
    #[serde(default)]
    pub cover_mime: Option<String>,
}

/// 歌单自定义封面变更响应。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct PlaylistCoverMutationResponse {
    /// 歌单名。
    pub name: String,
    /// 新的封面 Blob SHA-256（移除后为 `None`）。
    pub cover_blob_sha256: Option<String>,
    /// 封面 MIME 类型（移除后为 `None`）。
    pub mime: Option<String>,
}

/// 创建歌单请求。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct PlaylistCreateRequest {
    /// 歌单名。
    pub name: String,
    /// 可选描述。
    #[serde(default)]
    pub description: Option<String>,
}

/// 创建或更新持久化智能歌单请求。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct SmartPlaylistUpsertRequest {
    /// 智能歌单名称（同名智能歌单原地更新规则）。
    pub name: String,
    /// `SmartQuery` 查询表达式（如 `tag:语言/日语 -tag:形式/伴奏 bpm>=140`）。
    pub query: String,
    /// 可选描述。
    #[serde(default)]
    pub description: Option<String>,
}

/// 创建或更新智能歌单响应。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct SmartPlaylistUpsertResponse {
    /// 智能歌单名称。
    pub name: String,
    /// 生效的 `SmartQuery` 表达式。
    pub query: String,
    /// 当前实时命中的曲目数量。
    pub matched_count: usize,
}

/// 重命名请求。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct PlaylistRenameRequest {
    /// 新名称。
    pub name: String,
}

/// 增删歌曲请求。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct PlaylistSongsRequest {
    /// 歌曲 ID 列表。
    pub song_ids: Vec<i64>,
}

/// 歌单载入查询参数。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema, IntoParams)]
pub struct PlaylistLoadQuery {
    /// 载入模式：`append` 或 `replace`（默认 replace）。
    #[serde(default)]
    pub mode: Option<String>,
    /// 是否立即播放。
    #[serde(default)]
    pub play: Option<bool>,
}

/// 歌单载入响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PlaylistLoadResponse {
    /// 歌单名。
    pub name: String,
    /// 载入模式。
    pub mode: String,
    /// 载入曲目数。
    pub count: usize,
    /// 是否触发了播放。
    pub played: bool,
}

/// 同步 smart 歌单响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PlaylistSyncResponse {
    /// 同步目标；空表示全部 smart。
    pub name: Option<String>,
    /// 歌单类型（固定 smart）。
    pub kind: String,
    /// 无 diff 时为 true（语义 unchanged，非功能未实现）。
    pub noop: bool,
    /// 新增成员数。
    pub added: usize,
    /// 移除成员数。
    pub removed: usize,
    /// 同步后总成员数。
    pub total: usize,
    /// `synced` 或 `unchanged`。
    pub message: String,
}

/// 变更结果响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PlaylistMutationResponse {
    /// 歌单名。
    pub name: String,
    /// 影响行数（可选）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub affected: Option<u64>,
}

/// 将 domain 错误映射为稳定 API 错误。
///
/// # 参数
/// - `err`：领域错误
///
/// # 返回值
/// - `ApiError`：HTTP 错误
pub(crate) fn map_playlist_error(err: crate::core::error::MeloError) -> ApiError {
    match err {
        crate::core::error::MeloError::Message(message) if message == "playlist_not_found" => {
            ApiError::not_found("playlist_not_found")
        }
        crate::core::error::MeloError::Message(message) if message == "playlist_conflict" => {
            ApiError {
                status: axum::http::StatusCode::CONFLICT,
                code: 1409,
                msg: "playlist_conflict".to_string(),
                data: None,
            }
        }
        crate::core::error::MeloError::Message(message) if message == "playlist_empty" => {
            ApiError {
                status: axum::http::StatusCode::CONFLICT,
                code: 1409,
                msg: "playlist_empty".to_string(),
                data: None,
            }
        }
        crate::core::error::MeloError::Message(message)
            if message == "playlist_not_smart"
                || message == "playlist_is_smart"
                || message == "playlist_is_folder"
                || message == "playlist_not_folder"
                || message == "invalid_folder_path"
                || message == "playlist_name_empty"
                || message.starts_with("invalid_playlist_json:") =>
        {
            ApiError {
                status: axum::http::StatusCode::BAD_REQUEST,
                code: 1001,
                msg: message,
                data: None,
            }
        }
        other => ApiError::from(other),
    }
}

/// 解析 load mode 字符串。
///
/// # 参数
/// - `mode`：可选 mode 文本
///
/// # 返回值
/// - `Result<LoadMode, ApiError>`：解析结果
fn parse_load_mode(mode: Option<&str>) -> Result<LoadMode, ApiError> {
    match mode.map(str::trim).filter(|value| !value.is_empty()) {
        None | Some("replace") => Ok(LoadMode::Replace),
        Some("append") => Ok(LoadMode::Append),
        Some(other) => Err(ApiError::invalid_request(format!(
            "invalid_load_mode:{other}"
        ))),
    }
}

/// 列出所有可见歌单（static + smart + visible ephemeral）。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Result<Json<ApiResponse<Vec<PlaylistSummaryResponse>>>, ApiError>`：统一列表
#[utoipa::path(
    get,
    path = "/api/playlists",
    responses((status = 200, body = crate::api::response::ApiResponse<Vec<PlaylistSummaryResponse>>))
)]
pub async fn list(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<Vec<PlaylistSummaryResponse>>>, ApiError> {
    let items = state
        .playlists
        .list_all()
        .await
        .map_err(map_playlist_error)?
        .into_iter()
        .map(|playlist| PlaylistSummaryResponse {
            name: playlist.name,
            kind: playlist.kind,
            count: playlist.count,
            total_duration_seconds: playlist.total_duration_seconds,
            updated_at: playlist.updated_at,
            cover_song_ids: playlist.cover_song_ids,
            description: playlist.description,
            folder_spec: playlist.folder_spec,
            smart_query: playlist.smart_query,
            cover_blob_sha256: playlist.cover_blob_sha256,
        })
        .collect::<Vec<_>>();
    Ok(Json(ApiResponse::ok(items)))
}

/// 查询单个歌单详情。
///
/// # 参数
/// - `state`：应用状态
/// - `name`：歌单名
///
/// # 返回值
/// - `Result<Json<ApiResponse<PlaylistDetailResponse>>, ApiError>`：详情
#[utoipa::path(
    get,
    path = "/api/playlists/{name}",
    operation_id = "playlist_show",
    params(("name" = String, Path, description = "歌单名")),
    responses(
        (status = 200, body = crate::api::response::ApiResponse<PlaylistDetailResponse>),
        (status = 404, body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn show(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<ApiResponse<PlaylistDetailResponse>>, ApiError> {
    let kind = state
        .playlists
        .resolve_kind(&name)
        .await
        .map_err(map_playlist_error)?
        .ok_or_else(|| ApiError::not_found("playlist_not_found"))?;

    let stored = state
        .playlists
        .stored_meta(&name)
        .await
        .map_err(map_playlist_error)?;
    let description = stored.as_ref().and_then(|s| s.description.clone());
    let cover_blob_sha256 = stored.as_ref().and_then(|s| s.cover_blob_sha256.clone());
    let folder_spec = stored
        .as_ref()
        .filter(|s| s.kind == "folder")
        .and_then(|s| s.source_key.as_deref())
        .and_then(|raw| serde_json::from_str::<FolderPlaylistSpec>(raw).ok());
    let smart_query = if kind == "smart" {
        state
            .playlists
            .resolve_smart_query(&name)
            .await
            .map_err(map_playlist_error)?
    } else {
        None
    };

    let songs = state
        .playlists
        .preview(&name)
        .await
        .map_err(map_playlist_error)?
        .into_iter()
        .map(|song| PlaylistPreviewSong {
            id: song.id,
            title: song.title,
            artist: song.artist,
            album: song.album,
            duration_seconds: song.duration_seconds,
            is_favorite: song.is_favorite,
            rating: song.rating,
            added_at: song.added_at,
            file_mtime: song.file_mtime,
            relative_path: song.relative_path,
            lyrics_source_kind: song.lyrics_source_kind,
        })
        .collect::<Vec<_>>();

    Ok(Json(ApiResponse::ok(PlaylistDetailResponse {
        name,
        kind,
        count: songs.len(),
        description,
        folder_spec,
        smart_query,
        cover_blob_sha256,
        songs,
    })))
}

/// 创建静态歌单。
///
/// # 参数
/// - `state`：应用状态
/// - `request`：创建请求
///
/// # 返回值
/// - `Result<Json<ApiResponse<PlaylistMutationResponse>>, ApiError>`：创建结果
#[utoipa::path(
    post,
    path = "/api/playlists",
    request_body = PlaylistCreateRequest,
    responses(
        (status = 200, body = crate::api::response::ApiResponse<PlaylistMutationResponse>),
        (status = 409, body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn create(
    State(state): State<AppState>,
    Json(request): Json<PlaylistCreateRequest>,
) -> Result<Json<ApiResponse<PlaylistMutationResponse>>, ApiError> {
    let name = request.name.trim();
    if name.is_empty() {
        return Err(ApiError::invalid_request("playlist_name_empty"));
    }

    state
        .playlists
        .create_static(name, request.description.as_deref())
        .await
        .map_err(map_playlist_error)?;

    Ok(Json(ApiResponse::ok(PlaylistMutationResponse {
        name: name.to_string(),
        affected: Some(1),
    })))
}

/// 创建或更新持久化于 SQLite 的动态智能歌单（支持标签、BPM、语言与自定义字段组合规则）。
///
/// # 参数
/// - `state`：应用状态
/// - `request`：歌单名称、SmartQuery 表达式与可选描述
///
/// # 返回值
/// - `Result<Json<ApiResponse<SmartPlaylistUpsertResponse>>, ApiError>`：创建结果与当前命中曲目数
#[utoipa::path(
    post,
    path = "/api/playlists/smart",
    request_body = SmartPlaylistUpsertRequest,
    responses(
        (status = 200, body = crate::api::response::ApiResponse<SmartPlaylistUpsertResponse>),
        (status = 400, body = crate::api::response::ApiResponse<serde_json::Value>),
        (status = 409, body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn upsert_smart(
    State(state): State<AppState>,
    Json(request): Json<SmartPlaylistUpsertRequest>,
) -> Result<Json<ApiResponse<SmartPlaylistUpsertResponse>>, ApiError> {
    let name = request.name.trim();
    let query = request.query.trim();
    if name.is_empty() {
        return Err(ApiError::invalid_request("playlist_name_empty"));
    }
    if query.is_empty() {
        return Err(ApiError::invalid_request("smart_query_empty"));
    }
    let matched_count = state
        .playlists
        .create_or_update_smart(name, query, request.description.as_deref())
        .await
        .map_err(map_playlist_error)?;

    Ok(Json(ApiResponse::ok(SmartPlaylistUpsertResponse {
        name: name.to_string(),
        query: query.to_string(),
        matched_count,
    })))
}

/// 删除静态歌单。
///
/// # 参数
/// - `state`：应用状态
/// - `name`：歌单名
///
/// # 返回值
/// - `Result<Json<ApiResponse<PlaylistMutationResponse>>, ApiError>`：删除结果
#[utoipa::path(
    delete,
    path = "/api/playlists/{name}",
    params(("name" = String, Path, description = "歌单名")),
    responses(
        (status = 200, body = crate::api::response::ApiResponse<PlaylistMutationResponse>),
        (status = 404, body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn delete(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<ApiResponse<PlaylistMutationResponse>>, ApiError> {
    let affected = state
        .playlists
        .delete(&name)
        .await
        .map_err(map_playlist_error)?;
    Ok(Json(ApiResponse::ok(PlaylistMutationResponse {
        name,
        affected: Some(affected),
    })))
}

/// 重命名静态歌单。
///
/// # 参数
/// - `state`：应用状态
/// - `name`：原歌单名
/// - `request`：新名称
///
/// # 返回值
/// - `Result<Json<ApiResponse<PlaylistMutationResponse>>, ApiError>`：重命名结果
#[utoipa::path(
    post,
    path = "/api/playlists/{name}/rename",
    params(("name" = String, Path, description = "原歌单名")),
    request_body = PlaylistRenameRequest,
    responses(
        (status = 200, body = crate::api::response::ApiResponse<PlaylistMutationResponse>),
        (status = 404, body = crate::api::response::ApiResponse<serde_json::Value>),
        (status = 409, body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn rename(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Json(request): Json<PlaylistRenameRequest>,
) -> Result<Json<ApiResponse<PlaylistMutationResponse>>, ApiError> {
    let new_name = request.name.trim();
    if new_name.is_empty() {
        return Err(ApiError::invalid_request("playlist_name_empty"));
    }

    state
        .playlists
        .rename(&name, new_name)
        .await
        .map_err(map_playlist_error)?;

    Ok(Json(ApiResponse::ok(PlaylistMutationResponse {
        name: new_name.to_string(),
        affected: Some(1),
    })))
}

/// 向静态歌单添加歌曲。
///
/// # 参数
/// - `state`：应用状态
/// - `name`：歌单名
/// - `request`：歌曲 ID 列表
///
/// # 返回值
/// - `Result<Json<ApiResponse<PlaylistMutationResponse>>, ApiError>`：写入结果
#[utoipa::path(
    post,
    path = "/api/playlists/{name}/add",
    params(("name" = String, Path, description = "歌单名")),
    request_body = PlaylistSongsRequest,
    responses((status = 200, body = crate::api::response::ApiResponse<PlaylistMutationResponse>))
)]
pub async fn add_songs(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Json(request): Json<PlaylistSongsRequest>,
) -> Result<Json<ApiResponse<PlaylistMutationResponse>>, ApiError> {
    if request.song_ids.is_empty() {
        return Err(ApiError::invalid_request("song_ids_empty"));
    }

    state
        .playlists
        .add_songs(&name, &request.song_ids)
        .await
        .map_err(map_playlist_error)?;

    Ok(Json(ApiResponse::ok(PlaylistMutationResponse {
        name,
        affected: Some(request.song_ids.len() as u64),
    })))
}

/// 从静态歌单移除歌曲。
///
/// # 参数
/// - `state`：应用状态
/// - `name`：歌单名
/// - `request`：歌曲 ID 列表
///
/// # 返回值
/// - `Result<Json<ApiResponse<PlaylistMutationResponse>>, ApiError>`：移除结果
#[utoipa::path(
    post,
    path = "/api/playlists/{name}/remove",
    params(("name" = String, Path, description = "歌单名")),
    request_body = PlaylistSongsRequest,
    responses((status = 200, body = crate::api::response::ApiResponse<PlaylistMutationResponse>))
)]
pub async fn remove_songs(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Json(request): Json<PlaylistSongsRequest>,
) -> Result<Json<ApiResponse<PlaylistMutationResponse>>, ApiError> {
    if request.song_ids.is_empty() {
        return Err(ApiError::invalid_request("song_ids_empty"));
    }

    let affected = state
        .playlists
        .remove_songs(&name, &request.song_ids)
        .await
        .map_err(map_playlist_error)?;

    Ok(Json(ApiResponse::ok(PlaylistMutationResponse {
        name,
        affected: Some(affected),
    })))
}

/// 将歌单载入播放队列。
///
/// # 参数
/// - `state`：应用状态
/// - `name`：歌单名
/// - `query`：mode/play 参数
///
/// # 返回值
/// - `Result<Json<ApiResponse<PlaylistLoadResponse>>, ApiError>`：载入结果
#[utoipa::path(
    post,
    path = "/api/playlists/{name}/load",
    params(
        ("name" = String, Path, description = "歌单名"),
        PlaylistLoadQuery
    ),
    responses((status = 200, body = crate::api::response::ApiResponse<PlaylistLoadResponse>))
)]
pub async fn load(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Query(query): Query<PlaylistLoadQuery>,
) -> Result<Json<ApiResponse<PlaylistLoadResponse>>, ApiError> {
    let mode = parse_load_mode(query.mode.as_deref())?;
    let play = query.play.unwrap_or(false);

    let result = state
        .playlists
        .load_to_queue(&name, mode, play, &state.player)
        .await
        .map_err(map_playlist_error)?;

    if let Some(kind) = state
        .playlists
        .resolve_kind(&name)
        .await
        .map_err(map_playlist_error)?
    {
        state.set_current_playlist_context(&name, &kind);
    }

    let mode_text = match result.mode {
        LoadMode::Append => "append",
        LoadMode::Replace => "replace",
    };

    Ok(Json(ApiResponse::ok(PlaylistLoadResponse {
        name: result.name,
        mode: mode_text.to_string(),
        count: result.count,
        played: result.played,
    })))
}

/// 同步 smart 歌单：按规则物化成员并返回 diff。
///
/// # 参数
/// - `state`：应用状态
/// - `query`：可选 name
///
/// # 返回值
/// - `Result<Json<ApiResponse<PlaylistSyncResponse>>, ApiError>`：同步结果
#[utoipa::path(
    post,
    path = "/api/playlists/sync",
    params(("name" = Option<String>, Query, description = "可选 smart 歌单名")),
    responses(
        (status = 200, body = crate::api::response::ApiResponse<PlaylistSyncResponse>),
        (status = 400, body = crate::api::response::ApiResponse<serde_json::Value>),
        (status = 404, body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn sync(
    State(state): State<AppState>,
    Query(query): Query<PlaylistSyncQuery>,
) -> Result<Json<ApiResponse<PlaylistSyncResponse>>, ApiError> {
    let result = state
        .playlists
        .sync_smart(query.name.as_deref())
        .await
        .map_err(map_playlist_error)?;
    Ok(Json(ApiResponse::ok(PlaylistSyncResponse {
        name: result.name,
        kind: result.kind,
        noop: result.noop,
        added: result.added,
        removed: result.removed,
        total: result.total,
        message: result.message,
    })))
}

/// sync 查询参数。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema, IntoParams)]
pub struct PlaylistSyncQuery {
    /// 可选歌单名。
    #[serde(default)]
    pub name: Option<String>,
}

/// 预览歌单内容。
///
/// # 参数
/// - `state`：应用状态
/// - `query`：查询参数
///
/// # 返回值
/// - `Result<Json<ApiResponse<PlaylistPreviewResponse>>, ApiError>`：歌单预览结果
#[utoipa::path(
    get,
    path = "/api/playlists/preview",
    params(("name" = String, Query, description = "歌单名")),
    responses((status = 200, body = crate::api::response::ApiResponse<PlaylistPreviewResponse>))
)]
pub async fn preview(
    State(state): State<AppState>,
    Query(query): Query<PlaylistPreviewQuery>,
) -> Result<Json<ApiResponse<PlaylistPreviewResponse>>, ApiError> {
    let songs = state
        .playlists
        .preview(&query.name)
        .await
        .map_err(map_playlist_error)?
        .into_iter()
        .map(|song| PlaylistPreviewSong {
            id: song.id,
            title: song.title,
            artist: song.artist,
            album: song.album,
            duration_seconds: song.duration_seconds,
            is_favorite: song.is_favorite,
            rating: song.rating,
            added_at: song.added_at,
            file_mtime: song.file_mtime,
            relative_path: song.relative_path,
            lyrics_source_kind: song.lyrics_source_kind,
        })
        .collect::<Vec<_>>();

    Ok(Json(ApiResponse::ok(PlaylistPreviewResponse {
        name: query.name,
        songs,
    })))
}

/// 从指定歌单和起播索引开始播放。
///
/// # 参数
/// - `state`：应用状态
/// - `request`：播放请求
///
/// # 返回值
/// - `Result<Json<ApiResponse<crate::core::model::tui::TuiSnapshot>>, ApiError>`：新的 TUI 聚合快照
#[utoipa::path(
    post,
    path = "/api/playlists/play",
    request_body = PlaylistPlayRequest,
    responses((status = 200, body = crate::api::response::ApiResponse<crate::core::model::tui::TuiSnapshot>))
)]
pub async fn play(
    State(state): State<AppState>,
    Json(request): Json<PlaylistPlayRequest>,
) -> Result<Json<ApiResponse<crate::core::model::tui::TuiSnapshot>>, ApiError> {
    let items = state
        .playlists
        .queue_items(&request.name)
        .await
        .map_err(map_playlist_error)?;
    let kind = state
        .playlists
        .list_all()
        .await
        .map_err(map_playlist_error)?
        .into_iter()
        .find(|playlist| playlist.name == request.name)
        .map(|playlist| playlist.kind)
        .unwrap_or_else(|| "static".to_string());

    state
        .player
        .replace_queue(items, request.start_index)
        .await
        .map_err(map_playlist_error)?;
    state.set_current_playlist_context(&request.name, &kind);

    state
        .tui_snapshot()
        .await
        .map(ApiResponse::ok)
        .map(Json)
        .map_err(ApiError::from)
}

/// 轻量提交歌单播放命令，不返回整页 TUI 聚合快照。
///
/// # 参数
/// - `state`：应用状态
/// - `request`：播放请求
///
/// # 返回值
/// - `Result<Json<ApiResponse<PlaylistPlayCommandResponse>>, ApiError>`：轻量播放命令结果
#[utoipa::path(
    post,
    path = "/api/playlists/play-command",
    request_body = PlaylistPlayRequest,
    responses((status = 200, body = crate::api::response::ApiResponse<PlaylistPlayCommandResponse>))
)]
pub async fn play_command(
    State(state): State<AppState>,
    Json(request): Json<PlaylistPlayRequest>,
) -> Result<Json<ApiResponse<PlaylistPlayCommandResponse>>, ApiError> {
    state
        .submit_playlist_play_command(&request.name, request.start_index)
        .await
        .map(ApiResponse::ok)
        .map(Json)
        .map_err(ApiError::from)
}

/// 读取指定歌单的自定义封面图片字节（支持强 `ETag` 与 `304 Not Modified`）。
///
/// # 参数
/// - `state`：应用状态
/// - `name`：歌单名
/// - `headers`：请求头
///
/// # 返回值
/// - `Result<Response, ApiError>`：图片字节响应或 404
#[utoipa::path(
    get,
    path = "/api/playlists/{name}/cover",
    operation_id = "playlist_get_cover",
    security(("bearerAuth"=[]),("sessionCookie"=[]),("mediaTicket"=[])),
    params(("name" = String, Path, description = "歌单名")),
    responses(
        (status = 200, description = "歌单自定义封面图片字节"),
        (status = 304, description = "封面未变更（命中 ETag）"),
        (status = 404, description = "歌单不存在或未设置自定义封面")
    )
)]
pub async fn get_cover(
    State(state): State<AppState>,
    Path(name): Path<String>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let stored = state
        .playlists
        .stored_meta(&name)
        .await
        .map_err(map_playlist_error)?
        .ok_or_else(|| ApiError::not_found("playlist_not_found"))?;
    let Some(sha) = stored.cover_blob_sha256.filter(|s| !s.is_empty()) else {
        return Err(ApiError::not_found("playlist_cover_not_found"));
    };

    let etag = format!("\"{sha}\"");
    let cache_control = "private, max-age=86400, must-revalidate";
    if headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|inm| {
            inm.split(',')
                .any(|candidate| candidate.trim() == etag || candidate.trim() == "*")
        })
    {
        return Ok((
            StatusCode::NOT_MODIFIED,
            [
                (
                    header::ETAG,
                    HeaderValue::from_str(&etag).unwrap_or_else(|_| HeaderValue::from_static("")),
                ),
                (
                    header::CACHE_CONTROL,
                    HeaderValue::from_static(cache_control),
                ),
            ],
        )
            .into_response());
    }

    let Some((record, bytes)) = state.blobs.read_blob(&sha).await? else {
        return Err(ApiError::not_found("playlist_cover_blob_missing"));
    };
    let content_type = HeaderValue::from_str(&record.mime)
        .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
    let total = bytes.len().to_string();

    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, content_type),
            (
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
            (
                header::ETAG,
                HeaderValue::from_str(&etag).unwrap_or_else(|_| HeaderValue::from_static("")),
            ),
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static(cache_control),
            ),
            (
                header::CONTENT_LENGTH,
                HeaderValue::from_str(&total).unwrap_or_else(|_| HeaderValue::from_static("0")),
            ),
        ],
        Body::from(bytes),
    )
        .into_response())
}

/// 上传或更换指定歌单的自定义封面（内容寻址存入 `BlobStore`）。
///
/// # 参数
/// - `state`：应用状态
/// - `name`：歌单名
/// - `req`：封面图片 Base64 载荷
///
/// # 返回值
/// - `Result<Json<ApiResponse<PlaylistCoverMutationResponse>>, ApiError>`：更新后的封面引用
#[utoipa::path(
    put,
    path = "/api/playlists/{name}/cover",
    operation_id = "playlist_put_cover",
    params(("name" = String, Path, description = "歌单名")),
    request_body = UploadPlaylistCoverRequest,
    responses(
        (status = 200, description = "歌单封面已更新", body = crate::api::response::ApiResponse<PlaylistCoverMutationResponse>),
        (status = 404, description = "歌单不存在")
    ),
    security(("bearerAuth" = []))
)]
pub async fn put_cover(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Json(req): Json<UploadPlaylistCoverRequest>,
) -> Result<Json<ApiResponse<PlaylistCoverMutationResponse>>, ApiError> {
    if state
        .playlists
        .stored_meta(&name)
        .await
        .map_err(map_playlist_error)?
        .is_none()
    {
        return Err(ApiError::not_found("playlist_not_found"));
    }

    let (bytes, mime, _ext) = crate::domain::library::sidecar::decode_cover_base64(
        &req.cover_base64,
        req.cover_mime.as_deref(),
    )
    .map_err(|err| ApiError::invalid_request(err.to_string()))?;

    let blob = state
        .blobs
        .put_blob(
            crate::domain::storage::BlobKind::PlaylistCover,
            &mime,
            &bytes,
        )
        .await?;
    state
        .playlists
        .set_cover_blob(&name, Some(&blob.sha256))
        .await
        .map_err(map_playlist_error)?;

    Ok(Json(ApiResponse::ok(PlaylistCoverMutationResponse {
        name,
        cover_blob_sha256: Some(blob.sha256),
        mime: Some(blob.mime),
    })))
}

/// 移除指定歌单的自定义封面（原 Blob 将变为孤儿，可由孤儿 GC 安全回收）。
///
/// # 参数
/// - `state`：应用状态
/// - `name`：歌单名
///
/// # 返回值
/// - `Result<Json<ApiResponse<PlaylistCoverMutationResponse>>, ApiError>`：移除结果
#[utoipa::path(
    delete,
    path = "/api/playlists/{name}/cover",
    operation_id = "playlist_delete_cover",
    params(("name" = String, Path, description = "歌单名")),
    responses(
        (status = 200, description = "歌单封面已移除", body = crate::api::response::ApiResponse<PlaylistCoverMutationResponse>),
        (status = 404, description = "歌单不存在")
    ),
    security(("bearerAuth" = []))
)]
pub async fn delete_cover(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<ApiResponse<PlaylistCoverMutationResponse>>, ApiError> {
    state
        .playlists
        .set_cover_blob(&name, None)
        .await
        .map_err(map_playlist_error)?;
    Ok(Json(ApiResponse::ok(PlaylistCoverMutationResponse {
        name,
        cover_blob_sha256: None,
        mime: None,
    })))
}
