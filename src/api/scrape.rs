//! 自动刮削批量批次（Batch Run）、待复核列表与单曲状态控制 HTTP 接口。

use axum::Json;
use axum::extract::{Path, Query, State};
use serde::Deserialize;
use utoipa::IntoParams;

use crate::api::error::ApiError;
use crate::api::response::ApiResponse;
use crate::daemon::app::AppState;
use crate::daemon::auto_scrape::{
    AutoScrapeReviewListResponse, SubmitAutoScrapeBatchRequest, SubmitAutoScrapeBatchResponse,
    UpdateSongScrapeStateRequest, UpdateSongScrapeStateResponse, list_review_items,
    submit_batch_run, update_song_scrape_state,
};

/// 待复核列表查询参数。
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
pub struct ListScrapeReviewsQuery {
    /// 返回条数上限（默认 50，最大 200）。
    #[serde(default)]
    pub limit: Option<usize>,
}

/// 为歌单、专辑、目录或多选歌曲提交一次 JobLoom 批量补全元数据批次（Batch Run）。
///
/// # 参数
/// - `state`：应用状态
/// - `req`：批量刮削范围请求
///
/// # 返回值
/// - `Result<Json<ApiResponse<SubmitAutoScrapeBatchResponse>>, ApiError>`：创建的 JobLoom Run ID 与跳过统计
#[utoipa::path(
    post,
    path = "/api/scrape/batch-run",
    request_body = SubmitAutoScrapeBatchRequest,
    responses(
        (status = 200, description = "批量刮削批次受理结果", body = crate::api::response::ApiResponse<SubmitAutoScrapeBatchResponse>)
    )
)]
pub async fn create_batch_run(
    State(state): State<AppState>,
    Json(req): Json<SubmitAutoScrapeBatchRequest>,
) -> Result<Json<ApiResponse<SubmitAutoScrapeBatchResponse>>, ApiError> {
    if req.song_ids.is_empty()
        && req
            .playlist_name
            .as_deref()
            .map(str::trim)
            .is_none_or(str::is_empty)
        && req.album_id.is_none()
        && req.root_id.is_none()
    {
        return Err(ApiError::invalid_request("scrape_batch_target_required"));
    }
    let resp = submit_batch_run(&state, &req)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(resp)))
}

/// 查询因置信度不足或版本冲突被自动刮削护栏拦截的待人工复核曲目列表。
///
/// # 参数
/// - `state`：应用状态
/// - `query`：分页上限参数
///
/// # 返回值
/// - `Result<Json<ApiResponse<AutoScrapeReviewListResponse>>, ApiError>`：待复核曲目列表
#[utoipa::path(
    get,
    path = "/api/scrape/reviews",
    params(ListScrapeReviewsQuery),
    responses(
        (status = 200, description = "待人工复核曲目列表", body = crate::api::response::ApiResponse<AutoScrapeReviewListResponse>)
    )
)]
pub async fn list_reviews(
    State(state): State<AppState>,
    Query(query): Query<ListScrapeReviewsQuery>,
) -> Result<Json<ApiResponse<AutoScrapeReviewListResponse>>, ApiError> {
    let resp = list_review_items(state.library.settings(), query.limit.unwrap_or(50))
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(resp)))
}

/// 更新单曲自动刮削状态（标记纯音乐 / 忽略并锁定 / 解锁 / 立即高优重刮）。
///
/// # 参数
/// - `state`：应用状态
/// - `song_id`：目标歌曲 ID
/// - `req`：状态更新动作
///
/// # 返回值
/// - `Result<Json<ApiResponse<UpdateSongScrapeStateResponse>>, ApiError>`：更新后的状态摘要
#[utoipa::path(
    post,
    path = "/api/scrape/songs/{id}/state",
    params(("id" = i64, Path, description = "目标歌曲 ID")),
    request_body = UpdateSongScrapeStateRequest,
    responses(
        (status = 200, description = "单曲自动刮削状态已更新", body = crate::api::response::ApiResponse<UpdateSongScrapeStateResponse>),
        (status = 404, description = "歌曲不存在")
    )
)]
pub async fn update_song_state(
    State(state): State<AppState>,
    Path(song_id): Path<i64>,
    Json(req): Json<UpdateSongScrapeStateRequest>,
) -> Result<Json<ApiResponse<UpdateSongScrapeStateResponse>>, ApiError> {
    let resp = update_song_scrape_state(&state, song_id, req.action)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(resp)))
}
