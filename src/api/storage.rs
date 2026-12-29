use axum::{Json, extract::State};

use crate::api::error::ApiError;
use crate::api::response::ApiResponse;
use crate::daemon::app::AppState;
use crate::domain::storage::{
    BlobGcResult, OverlayWritebackInput, OverlayWritebackResult, SongOverlayListResponse,
    StorageOverview,
};

/// 查询「存储与缓存」双分区总览（不可丢 `BlobStore` 真源资产 vs 可重建 LRU 缓存）。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Result<Json<ApiResponse<StorageOverview>>, ApiError>`：存储与缓存统计总览
#[utoipa::path(
    get,
    path = "/api/storage/overview",
    operation_id = "storage_overview",
    responses(
        (status = 200, description = "存储与缓存双分区统计", body = crate::api::response::ApiResponse<StorageOverview>)
    ),
    security(("bearerAuth" = []))
)]
pub async fn overview(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<StorageOverview>>, ApiError> {
    let data = state
        .blobs
        .storage_overview(
            state.transcoder.cache_dir(),
            state.transcoder.max_cache_bytes(),
        )
        .await?;
    Ok(Json(ApiResponse::ok(data)))
}

/// 手动触发孤儿 Blob 安全 GC 清理（仅清理无任何业务引用的 Blob，绝不误删仍在使用的资产）。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Result<Json<ApiResponse<BlobGcResult>>, ApiError>`：清理统计
#[utoipa::path(
    post,
    path = "/api/storage/blobs/gc",
    operation_id = "storage_gc_orphan_blobs",
    responses(
        (status = 200, description = "孤儿 Blob 清理结果", body = crate::api::response::ApiResponse<BlobGcResult>)
    ),
    security(("bearerAuth" = []))
)]
pub async fn gc_orphan_blobs(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<BlobGcResult>>, ApiError> {
    let res = state.blobs.gc_orphan_blobs().await?;
    Ok(Json(ApiResponse::ok(res)))
}

/// 列出当前所有生效中的只读曲库本地覆盖层（封面与歌词）。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Result<Json<ApiResponse<SongOverlayListResponse>>, ApiError>`：覆盖层曲目列表
#[utoipa::path(
    get,
    path = "/api/storage/overlays",
    operation_id = "storage_list_overlays",
    responses(
        (status = 200, description = "只读覆盖层列表", body = crate::api::response::ApiResponse<SongOverlayListResponse>)
    ),
    security(("bearerAuth" = []))
)]
pub async fn list_overlays(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<SongOverlayListResponse>>, ApiError> {
    let list = state.blobs.list_active_overlays(&state.library).await?;
    Ok(Json(ApiResponse::ok(list)))
}

/// 解除只读后，一键将本地覆盖层中的封面/歌词原子回写进音频本体并释放对应覆盖层。
///
/// # 参数
/// - `state`：应用状态
/// - `req`：目标曲目与孤儿 GC 选项
///
/// # 返回值
/// - `Result<Json<ApiResponse<OverlayWritebackResult>>, ApiError>`：批量回写结果
#[utoipa::path(
    post,
    path = "/api/storage/overlays/writeback",
    operation_id = "storage_writeback_overlays",
    request_body = OverlayWritebackInput,
    responses(
        (status = 200, description = "批量回写结果", body = crate::api::response::ApiResponse<OverlayWritebackResult>)
    ),
    security(("bearerAuth" = []))
)]
pub async fn writeback_overlays(
    State(state): State<AppState>,
    Json(req): Json<OverlayWritebackInput>,
) -> Result<Json<ApiResponse<OverlayWritebackResult>>, ApiError> {
    let res = state
        .blobs
        .writeback_overlays_into_audio(&state.library, req)
        .await?;
    Ok(Json(ApiResponse::ok(res)))
}
