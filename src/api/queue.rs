use axum::http::HeaderMap;
use axum::{Json, extract::State};
use utoipa::ToSchema;

use crate::api::error::ApiError;
use crate::api::playback_scope::{PlaybackScope, resolve_playback_scope};
use crate::api::response::ApiResponse;
use crate::core::model::player::{PlayerSnapshot, QueueItem};
use crate::daemon::app::AppState;

/// 队列批量追加请求。
#[derive(Debug, serde::Serialize, serde::Deserialize, ToSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum QueueAddRequest {
    /// 原有客户端提交完整队列项。
    Items { items: Vec<QueueItem> },
    /// 由服务端批量解析本地歌曲，不向 MCP 暴露路径。
    Ids { song_ids: Vec<i64> },
}

async fn resolve_ids(state: &AppState, ids: Vec<i64>) -> Result<Vec<QueueItem>, ApiError> {
    if ids.is_empty() {
        return Err(ApiError::invalid_request("song_ids_required"));
    }
    state
        .library
        .queue_items_for_song_ids(&ids)
        .await
        .map_err(ApiError::from)
}

/// 基于单索引的队列请求。
#[derive(Debug, serde::Deserialize, ToSchema)]
pub struct QueueIndexRequest {
    /// 目标索引。
    pub index: usize,
}

/// 队列插入请求。
#[derive(Debug, serde::Serialize, serde::Deserialize, ToSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum QueueInsertRequest {
    /// 兼容原有单曲插入。
    Item { index: usize, item: QueueItem },
    /// 按请求顺序一次插入全部歌曲。
    Ids { index: usize, song_ids: Vec<i64> },
}

/// 队列删除请求。
#[derive(Debug, serde::Deserialize, ToSchema)]
pub struct QueueRemoveRequest {
    /// 待删除索引。
    pub index: usize,
}

/// 队列移动请求。
#[derive(Debug, serde::Deserialize, ToSchema)]
pub struct QueueMoveRequest {
    /// 源索引。
    pub from: usize,
    /// 目标索引。
    pub to: usize,
}

/// 批量向队列尾部追加歌曲。
///
/// # 参数
/// - `state`：应用状态
/// - `headers`：用于解析播放域
/// - `request`：追加请求
///
/// # 返回值
/// - `Json<PlayerSnapshot>`：最新播放器快照
#[utoipa::path(
    post,
    path = "/api/queue/add",
    request_body = QueueAddRequest,
    params(
        ("X-Melo-Client-Id" = Option<String>, Header, description = "客户端 UUID，local 域隔离键"),
        ("X-Melo-Playback-Target" = Option<String>, Header, description = "client | server")
    ),
    responses(
        (status = 200, body = crate::api::response::ApiResponse<PlayerSnapshot>),
        (status = 500, body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<QueueAddRequest>,
) -> Result<Json<ApiResponse<PlayerSnapshot>>, ApiError> {
    let items = match request {
        QueueAddRequest::Items { items } => items,
        QueueAddRequest::Ids { song_ids } => resolve_ids(&state, song_ids).await?,
    };
    let snapshot = match resolve_playback_scope(&headers)? {
        PlaybackScope::Server => {
            let snapshot = state.player.append_batch(items).await?;
            state.clear_current_playlist_context();
            snapshot
        }
        PlaybackScope::Client(id) => state.client_sessions.append_batch(&id, items)?,
    };
    Ok(Json(ApiResponse::ok(snapshot)))
}

/// 在指定位置插入歌曲。
///
/// # 参数
/// - `state`：应用状态
/// - `headers`：播放域头
/// - `request`：插入请求
///
/// # 返回值
/// - `Json<PlayerSnapshot>`：最新播放器快照
#[utoipa::path(
    post,
    path = "/api/queue/insert",
    request_body = QueueInsertRequest,
    responses(
        (status = 200, body = crate::api::response::ApiResponse<PlayerSnapshot>),
        (status = 400, body = crate::api::response::ApiResponse<serde_json::Value>),
        (status = 500, body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn insert(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<QueueInsertRequest>,
) -> Result<Json<ApiResponse<PlayerSnapshot>>, ApiError> {
    let (index, items) = match request {
        QueueInsertRequest::Item { index, item } => (index, vec![item]),
        QueueInsertRequest::Ids { index, song_ids } => {
            (index, resolve_ids(&state, song_ids).await?)
        }
    };
    let snapshot = match resolve_playback_scope(&headers)? {
        PlaybackScope::Server => {
            let snapshot = state.player.insert_batch(index, items).await?;
            state.clear_current_playlist_context();
            snapshot
        }
        PlaybackScope::Client(id) => state.client_sessions.insert_batch(&id, index, items)?,
    };
    Ok(Json(ApiResponse::ok(snapshot)))
}

/// 清空整个播放队列。
///
/// # 参数
/// - `state`：应用状态
/// - `headers`：播放域头
///
/// # 返回值
/// - `Json<PlayerSnapshot>`：最新播放器快照
#[utoipa::path(post, path = "/api/queue/clear", responses((status = 200, body = crate::api::response::ApiResponse<PlayerSnapshot>), (status = 500, body = crate::api::response::ApiResponse<serde_json::Value>)))]
pub async fn clear(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<ApiResponse<PlayerSnapshot>>, ApiError> {
    match resolve_playback_scope(&headers)? {
        PlaybackScope::Server => {
            let snapshot = state.player.clear().await.map_err(ApiError::from)?;
            state.clear_current_playlist_context();
            Ok(Json(ApiResponse::ok(snapshot)))
        }
        PlaybackScope::Client(client_id) => {
            let snapshot = state
                .client_sessions
                .clear(&client_id)
                .map_err(ApiError::from)?;
            Ok(Json(ApiResponse::ok(snapshot)))
        }
    }
}

/// 选择指定队列索引并播放（仅 server 域出声；client 域拒绝）。
///
/// # 参数
/// - `state`：应用状态
/// - `headers`：播放域头
/// - `request`：播放请求
///
/// # 返回值
/// - `Json<PlayerSnapshot>`：最新播放器快照
#[utoipa::path(
    post,
    path = "/api/queue/play",
    request_body = QueueIndexRequest,
    responses(
        (status = 200, body = crate::api::response::ApiResponse<PlayerSnapshot>),
        (status = 400, body = crate::api::response::ApiResponse<serde_json::Value>),
        (status = 409, body = crate::api::response::ApiResponse<serde_json::Value>),
        (status = 500, body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn play_index(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<QueueIndexRequest>,
) -> Result<Json<ApiResponse<PlayerSnapshot>>, ApiError> {
    match resolve_playback_scope(&headers)? {
        PlaybackScope::Server => {
            let client_id = crate::api::playback_scope::optional_client_id(&headers)?;
            state
                .output_lock
                .ensure_controller(
                    client_id.as_deref(),
                    std::time::Instant::now(),
                    state.settings.player.output_lock_ttl_secs,
                )
                .map_err(ApiError::from)?;
            state
                .player
                .play_index(request.index)
                .await
                .map(ApiResponse::ok)
                .map(Json)
                .map_err(ApiError::from)
        }
        PlaybackScope::Client(_) => Err(ApiError::client_scope_no_server_output()),
    }
}

/// 选择指定队列索引但不启动后端出声（供浏览器播放模式）。
///
/// # 参数
/// - `state`：应用状态
/// - `headers`：播放域头
/// - `request`：索引请求
///
/// # 返回值
/// - `Json<PlayerSnapshot>`：最新播放器快照
#[utoipa::path(
    post,
    path = "/api/queue/select",
    request_body = QueueIndexRequest,
    responses(
        (status = 200, body = crate::api::response::ApiResponse<PlayerSnapshot>),
        (status = 400, body = crate::api::response::ApiResponse<serde_json::Value>),
        (status = 500, body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn select_index(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<QueueIndexRequest>,
) -> Result<Json<ApiResponse<PlayerSnapshot>>, ApiError> {
    match resolve_playback_scope(&headers)? {
        PlaybackScope::Server => state
            .player
            .select_index(request.index)
            .await
            .map(ApiResponse::ok)
            .map(Json)
            .map_err(ApiError::from),
        PlaybackScope::Client(client_id) => state
            .client_sessions
            .select_index(&client_id, request.index)
            .map(ApiResponse::ok)
            .map(Json)
            .map_err(ApiError::from),
    }
}

/// 删除指定队列项。
///
/// # 参数
/// - `state`：应用状态
/// - `headers`：播放域头
/// - `request`：删除请求
///
/// # 返回值
/// - `Json<PlayerSnapshot>`：最新播放器快照
#[utoipa::path(
    post,
    path = "/api/queue/remove",
    request_body = QueueRemoveRequest,
    responses(
        (status = 200, body = crate::api::response::ApiResponse<PlayerSnapshot>),
        (status = 400, body = crate::api::response::ApiResponse<serde_json::Value>),
        (status = 500, body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn remove(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<QueueRemoveRequest>,
) -> Result<Json<ApiResponse<PlayerSnapshot>>, ApiError> {
    match resolve_playback_scope(&headers)? {
        PlaybackScope::Server => {
            let snapshot = state
                .player
                .remove(request.index)
                .await
                .map_err(ApiError::from)?;
            state.clear_current_playlist_context();
            Ok(Json(ApiResponse::ok(snapshot)))
        }
        PlaybackScope::Client(client_id) => {
            let snapshot = state
                .client_sessions
                .remove(&client_id, request.index)
                .map_err(ApiError::from)?;
            Ok(Json(ApiResponse::ok(snapshot)))
        }
    }
}

/// 移动指定队列项。
///
/// # 参数
/// - `state`：应用状态
/// - `headers`：播放域头
/// - `request`：移动请求
///
/// # 返回值
/// - `Json<PlayerSnapshot>`：最新播放器快照
#[utoipa::path(
    post,
    path = "/api/queue/move",
    request_body = QueueMoveRequest,
    responses(
        (status = 200, body = crate::api::response::ApiResponse<PlayerSnapshot>),
        (status = 400, body = crate::api::response::ApiResponse<serde_json::Value>),
        (status = 500, body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn move_item(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<QueueMoveRequest>,
) -> Result<Json<ApiResponse<PlayerSnapshot>>, ApiError> {
    match resolve_playback_scope(&headers)? {
        PlaybackScope::Server => {
            let snapshot = state
                .player
                .move_item(request.from, request.to)
                .await
                .map_err(ApiError::from)?;
            state.clear_current_playlist_context();
            Ok(Json(ApiResponse::ok(snapshot)))
        }
        PlaybackScope::Client(client_id) => {
            let snapshot = state
                .client_sessions
                .move_item(&client_id, request.from, request.to)
                .map_err(ApiError::from)?;
            Ok(Json(ApiResponse::ok(snapshot)))
        }
    }
}
