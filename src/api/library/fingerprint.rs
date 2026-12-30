use axum::Json;
use axum::extract::{Query, State};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::api::error::ApiError;
use crate::api::response::ApiResponse;
use crate::daemon::app::AppState;
use crate::domain::library::fingerprint::{
    DEFAULT_MIN_SIMILARITY, DuplicateMatchKind, DuplicatesReport, FingerprintComputeOptions,
    FingerprintCoverageSummary, FingerprintJobSnapshot, ResolveDuplicateRequest,
    ResolveDuplicateResult, dismiss_duplicate_group, find_library_duplicates_with_cache,
    get_fingerprint_coverage, resolve_duplicate_group, undismiss_duplicate_group,
};

/// 声学指纹覆盖统计与后台任务状态响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct FingerprintStatusResponse {
    /// 曲库声学指纹覆盖率统计摘要。
    pub coverage: FingerprintCoverageSummary,
    /// 当前是否有后台指纹计算任务正在运行。
    pub running: bool,
    /// 当前或最近一次后台指纹计算任务快照。
    pub job: Option<FingerprintJobSnapshot>,
}

/// 取消后台指纹计算任务响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct FingerprintCancelResponse {
    /// 是否成功向正在运行的任务发送了取消信号。
    pub cancelled: bool,
}

/// 跨格式查重查询参数。
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
pub struct DuplicatesQuery {
    /// 声学指纹最低相似度阈值（`0.70..=0.99`，默认 `0.90`）。
    pub min_similarity: Option<f64>,
    /// 是否包含用户已标记「忽略 / 非重复」的分组（默认 `false`）。
    pub include_dismissed: Option<bool>,
    /// 可选按命中类型过滤：`exact_hash` / `acoustid` / `acoustic`。
    pub match_kind: Option<DuplicateMatchKind>,
}

/// 标记重复分组为「忽略 / 非重复」请求体。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DismissDuplicateRequest {
    /// 需互相标记为非重复的曲目 ID 列表（至少 2 个）。
    pub song_ids: Vec<i64>,
    /// 可选忽略原因备注（如「Live 版与录音室版」）。
    #[serde(default)]
    pub reason: Option<String>,
}

/// 撤销「忽略 / 非重复」标记请求体。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UndismissDuplicateRequest {
    /// 需撤销忽略的曲目 ID 列表（至少 2 个）。
    pub song_ids: Vec<i64>,
}

/// 忽略 / 撤销忽略操作结果。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DismissDuplicateResponse {
    /// 受影响的曲目配对数。
    pub affected_pairs: u64,
}

/// 查询曲库声学指纹覆盖率与当前后台计算任务状态。
///
/// # 参数
/// - `state`：应用共享状态
///
/// # 返回值
/// - `Result<Json<ApiResponse<FingerprintStatusResponse>>, ApiError>`：覆盖率与任务快照
#[utoipa::path(
    get,
    path = "/api/library/fingerprints/status",
    responses(
        (status = 200, description = "声学指纹覆盖率与任务状态", body = crate::api::response::ApiResponse<FingerprintStatusResponse>),
        (status = 500, description = "查询失败", body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn fingerprint_status(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<FingerprintStatusResponse>>, ApiError> {
    let coverage = get_fingerprint_coverage(&state.settings)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(FingerprintStatusResponse {
        coverage,
        running: state.fingerprint_manager.is_running(),
        job: state.fingerprint_manager.snapshot(),
    })))
}

/// 启动后台低优先级声学指纹按需计算任务（严格只读打开原文件，结果仅写 SQLite）。
///
/// # 参数
/// - `state`：应用共享状态
/// - `payload`：可选过滤与重算选项
///
/// # 返回值
/// - `Result<Json<ApiResponse<FingerprintJobSnapshot>>, ApiError>`：任务快照
#[utoipa::path(
    post,
    path = "/api/library/fingerprints/compute",
    request_body = Option<FingerprintComputeOptions>,
    responses(
        (status = 200, description = "已启动或正在运行的后台指纹计算任务", body = crate::api::response::ApiResponse<FingerprintJobSnapshot>),
        (status = 500, description = "启动失败", body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn start_fingerprint_compute(
    State(state): State<AppState>,
    payload: Option<Json<FingerprintComputeOptions>>,
) -> Result<Json<ApiResponse<FingerprintJobSnapshot>>, ApiError> {
    let options = payload.map(|Json(v)| v).unwrap_or_default();
    let snapshot = state
        .fingerprint_manager
        .start_background_compute(state.settings.clone(), options);
    Ok(Json(ApiResponse::ok(snapshot)))
}

/// 请求取消当前正在进行的后台声学指纹计算任务。
///
/// # 参数
/// - `state`：应用共享状态
///
/// # 返回值
/// - `Result<Json<ApiResponse<FingerprintCancelResponse>>, ApiError>`：取消结果
#[utoipa::path(
    post,
    path = "/api/library/fingerprints/cancel",
    responses(
        (status = 200, description = "取消请求结果", body = crate::api::response::ApiResponse<FingerprintCancelResponse>)
    )
)]
pub async fn cancel_fingerprint_compute(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<FingerprintCancelResponse>>, ApiError> {
    Ok(Json(ApiResponse::ok(FingerprintCancelResponse {
        cancelled: state.fingerprint_manager.cancel(),
    })))
}

/// 执行曲库跨格式查重（综合 `audio_hash`、`ACOUSTID_ID` 与 Chromaprint 声学指纹相似度）。
///
/// # 参数
/// - `state`：应用共享状态
/// - `query`：阈值、忽略项显示与匹配类型过滤参数
///
/// # 返回值
/// - `Result<Json<ApiResponse<DuplicatesReport>>, ApiError>`：重复曲目分组报告
#[utoipa::path(
    get,
    path = "/api/library/duplicates",
    params(DuplicatesQuery),
    responses(
        (status = 200, description = "跨格式查重分组报告", body = crate::api::response::ApiResponse<DuplicatesReport>),
        (status = 500, description = "查重失败", body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn list_library_duplicates(
    State(state): State<AppState>,
    Query(query): Query<DuplicatesQuery>,
) -> Result<Json<ApiResponse<DuplicatesReport>>, ApiError> {
    let min_similarity = query.min_similarity.unwrap_or(DEFAULT_MIN_SIMILARITY);
    let include_dismissed = query.include_dismissed.unwrap_or(false);
    let report = find_library_duplicates_with_cache(
        &state.settings,
        Some(&state.fingerprint_manager),
        min_similarity,
        include_dismissed,
        query.match_kind,
    )
    .await
    .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(report)))
}

/// 将指定重复分组标记为「忽略 / 非重复」（如 Live 版与录音室版）。
///
/// # 参数
/// - `state`：应用共享状态
/// - `req`：需互相忽略的曲目 ID 列表与可选备注
///
/// # 返回值
/// - `Result<Json<ApiResponse<DismissDuplicateResponse>>, ApiError>`：写入的配对数
#[utoipa::path(
    post,
    path = "/api/library/duplicates/dismiss",
    request_body = DismissDuplicateRequest,
    responses(
        (status = 200, description = "标记忽略成功", body = crate::api::response::ApiResponse<DismissDuplicateResponse>),
        (status = 400, description = "请求无效", body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn dismiss_duplicates(
    State(state): State<AppState>,
    Json(req): Json<DismissDuplicateRequest>,
) -> Result<Json<ApiResponse<DismissDuplicateResponse>>, ApiError> {
    if req.song_ids.len() < 2 {
        return Err(ApiError::invalid_request(
            "至少需要 2 首歌曲才能标记为非重复",
        ));
    }
    let affected_pairs =
        dismiss_duplicate_group(&state.settings, &req.song_ids, req.reason.as_deref())
            .await
            .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(DismissDuplicateResponse {
        affected_pairs,
    })))
}

/// 撤销指定曲目组的「忽略 / 非重复」标记。
///
/// # 参数
/// - `state`：应用共享状态
/// - `req`：需撤销忽略的曲目 ID 列表
///
/// # 返回值
/// - `Result<Json<ApiResponse<DismissDuplicateResponse>>, ApiError>`：移除的配对数
#[utoipa::path(
    post,
    path = "/api/library/duplicates/undismiss",
    request_body = UndismissDuplicateRequest,
    responses(
        (status = 200, description = "撤销忽略成功", body = crate::api::response::ApiResponse<DismissDuplicateResponse>),
        (status = 400, description = "请求无效", body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn undismiss_duplicates(
    State(state): State<AppState>,
    Json(req): Json<UndismissDuplicateRequest>,
) -> Result<Json<ApiResponse<DismissDuplicateResponse>>, ApiError> {
    if req.song_ids.len() < 2 {
        return Err(ApiError::invalid_request("至少需要 2 首歌曲才能撤销忽略"));
    }
    let affected_pairs = undismiss_duplicate_group(&state.settings, &req.song_ids)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(DismissDuplicateResponse {
        affected_pairs,
    })))
}

/// 非只读模式下安全归并并清理重复副本（移入隔离回收站 + 可选合并收藏/评分/歌单/听歌记录）。
///
/// # 参数
/// - `state`：应用共享状态
/// - `req`：保留曲目与待清理副本清单
///
/// # 返回值
/// - `Result<Json<ApiResponse<ResolveDuplicateResult>>, ApiError>`：安全清理与合并结果
#[utoipa::path(
    post,
    path = "/api/library/duplicates/resolve",
    request_body = ResolveDuplicateRequest,
    responses(
        (status = 200, description = "安全归并清理完成", body = crate::api::response::ApiResponse<ResolveDuplicateResult>),
        (status = 400, description = "请求无效", body = crate::api::response::ApiResponse<serde_json::Value>),
        (status = 403, description = "曲库处于只读保护模式", body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn resolve_duplicates(
    State(state): State<AppState>,
    Json(req): Json<ResolveDuplicateRequest>,
) -> Result<Json<ApiResponse<ResolveDuplicateResult>>, ApiError> {
    if req.remove_song_ids.is_empty() {
        return Err(ApiError::invalid_request(
            "请至少选择 1 首要移入隔离回收站的重复副本",
        ));
    }
    let result = resolve_duplicate_group(&state.settings, &req)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(result)))
}
