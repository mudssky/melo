use axum::{
    Json,
    extract::{Query, State},
};
use serde::Deserialize;
use utoipa::{IntoParams, ToSchema};

use crate::api::error::ApiError;
use crate::api::response::ApiResponse;
use crate::daemon::app::AppState;

/// 曲目内容查询参数。
#[derive(Debug, Deserialize, IntoParams, ToSchema)]
pub struct TrackContentQuery {
    /// 歌曲 ID。
    pub song_id: i64,
}

/// 返回指定歌曲的低频内容快照。
///
/// # 参数
/// - `state`：应用状态
/// - `query`：曲目内容查询参数
///
/// # 返回值
/// - `Result<Json<ApiResponse<TrackContentSnapshot>>, ApiError>`：曲目内容响应
#[utoipa::path(
    get,
    path = "/api/tracks/content",
    params(TrackContentQuery),
    responses(
        (status = 200, description = "曲目内容快照", body = crate::api::response::ApiResponse<crate::core::model::track_content::TrackContentSnapshot>),
        (status = 401, description = "未授权", body = crate::api::response::ApiResponse<serde_json::Value>),
        (status = 404, description = "歌曲不存在", body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn content(
    State(state): State<AppState>,
    Query(query): Query<TrackContentQuery>,
) -> Result<Json<ApiResponse<crate::core::model::track_content::TrackContentSnapshot>>, ApiError> {
    state
        .library
        .track_content(query.song_id)
        .await
        .map(ApiResponse::ok)
        .map(Json)
        .map_err(ApiError::from)
}

/// 强制刷新并返回指定歌曲的低频内容快照。
///
/// # 参数
/// - `state`：应用状态
/// - `query`：曲目内容查询参数
///
/// # 返回值
/// - `Result<Json<ApiResponse<TrackContentSnapshot>>, ApiError>`：刷新后的曲目内容响应
#[utoipa::path(
    get,
    path = "/api/tracks/refresh",
    params(TrackContentQuery),
    responses(
        (status = 200, description = "刷新后的曲目内容快照", body = crate::api::response::ApiResponse<crate::core::model::track_content::TrackContentSnapshot>),
        (status = 401, description = "未授权", body = crate::api::response::ApiResponse<serde_json::Value>),
        (status = 404, description = "歌曲不存在", body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn refresh(
    State(state): State<AppState>,
    Query(query): Query<TrackContentQuery>,
) -> Result<Json<ApiResponse<crate::core::model::track_content::TrackContentSnapshot>>, ApiError> {
    state
        .library
        .refresh_track_content(query.song_id)
        .await
        .map(ApiResponse::ok)
        .map(Json)
        .map_err(ApiError::from)
}
