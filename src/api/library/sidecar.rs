use axum::{
    Json,
    extract::{Path, Query, State},
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::api::error::ApiError;
use crate::api::response::ApiResponse;
use crate::daemon::app::AppState;
use crate::domain::library::sidecar::{
    PackSidecarsInput, PackSidecarsResult, SaveSongAssetsInput, SaveSongAssetsResult,
    SidecarPackPreview, pack_sidecars_into_audio, save_song_assets, scan_sidecar_pack_candidates,
};

/// 扫描曲库旁置 Sidecar 预览查询参数。
#[derive(Debug, Clone, Default, Deserialize, Serialize, IntoParams, ToSchema)]
pub struct SidecarScanQuery {
    /// 可选曲库根目录 ID 过滤。
    pub root_id: Option<i64>,
    /// 最多检查的已索引曲目数（默认 `5000`）。
    pub limit: Option<usize>,
}

/// 保存单曲歌词和/或封面（支持写入音频内嵌、旁置 Sidecar 文件或只读本地覆盖层）。
///
/// # 参数
/// - `state`：应用状态
/// - `song_id`：歌曲 ID
/// - `req`：目标位置、歌词文本与封面载荷
///
/// # 返回值
/// - `Result<Json<ApiResponse<SaveSongAssetsResult>>, ApiError>`：落盘位置与结果摘要
#[utoipa::path(
    post,
    path = "/api/library/songs/{id}/assets",
    operation_id = "library_save_song_assets",
    params(
        ("id" = i64, Path, description = "歌曲 ID")
    ),
    request_body = SaveSongAssetsInput,
    responses(
        (status = 200, description = "保存成功", body = crate::api::response::ApiResponse<SaveSongAssetsResult>),
        (status = 403, description = "曲库只读禁止直接写回"),
        (status = 404, description = "歌曲不存在")
    ),
    security(("bearerAuth" = []))
)]
pub async fn save_song_assets_api(
    State(state): State<AppState>,
    Path(song_id): Path<i64>,
    Json(req): Json<SaveSongAssetsInput>,
) -> Result<Json<ApiResponse<SaveSongAssetsResult>>, ApiError> {
    let result = save_song_assets(&state.library, song_id, req).await?;
    Ok(Json(ApiResponse::ok(result)))
}

/// 扫描曲库旁置歌词与封面文件，返回一键打包内嵌前的预览清单。
///
/// # 参数
/// - `state`：应用状态
/// - `query`：可选根目录过滤与扫描上限
///
/// # 返回值
/// - `Result<Json<ApiResponse<SidecarPackPreview>>, ApiError>`：旁置资源候选清单
#[utoipa::path(
    get,
    path = "/api/library/sidecars/scan",
    operation_id = "library_scan_sidecars",
    params(SidecarScanQuery),
    responses(
        (status = 200, description = "旁置 Sidecar 预览清单", body = crate::api::response::ApiResponse<SidecarPackPreview>)
    ),
    security(("bearerAuth" = []))
)]
pub async fn scan_sidecars(
    State(state): State<AppState>,
    Query(query): Query<SidecarScanQuery>,
) -> Result<Json<ApiResponse<SidecarPackPreview>>, ApiError> {
    let preview = scan_sidecar_pack_candidates(&state.library, query.root_id, query.limit).await?;
    Ok(Json(ApiResponse::ok(preview)))
}

/// 一键将旁置 Sidecar 歌词与封面原子打包内嵌进音频本体（严格遵守只读保护与回收站安全边界）。
///
/// # 参数
/// - `state`：应用状态
/// - `req`：打包范围与原旁置文件处置方式
///
/// # 返回值
/// - `Result<Json<ApiResponse<PackSidecarsResult>>, ApiError>`：打包汇总结果与逐曲明细
#[utoipa::path(
    post,
    path = "/api/library/sidecars/pack",
    operation_id = "library_pack_sidecars",
    request_body = PackSidecarsInput,
    responses(
        (status = 200, description = "打包完成汇总", body = crate::api::response::ApiResponse<PackSidecarsResult>)
    ),
    security(("bearerAuth" = []))
)]
pub async fn pack_sidecars(
    State(state): State<AppState>,
    Json(req): Json<PackSidecarsInput>,
) -> Result<Json<ApiResponse<PackSidecarsResult>>, ApiError> {
    let result = pack_sidecars_into_audio(&state.library, req).await?;
    Ok(Json(ApiResponse::ok(result)))
}
