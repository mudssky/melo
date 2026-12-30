use axum::Json;
use axum::extract::State;

use crate::api::error::ApiError;
use crate::api::response::ApiResponse;
use crate::daemon::app::AppState;
use crate::domain::library::organize::{
    OrganizeApplyRequest, OrganizeApplyResponse, OrganizePresetsResponse, OrganizePreviewRequest,
    OrganizePreviewResponse, apply_library_organize, list_organize_presets,
    preview_library_organize,
};

/// 获取内置路径整理预设模板与受支持的模板变量说明。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `Json<ApiResponse<OrganizePresetsResponse>>`：预设模板与变量目录
#[utoipa::path(
    get,
    path = "/api/library/organize/presets",
    responses(
        (status = 200, description = "路径整理内置预设与变量列表", body = crate::api::response::ApiResponse<OrganizePresetsResponse>)
    )
)]
pub async fn organize_presets() -> Json<ApiResponse<OrganizePresetsResponse>> {
    Json(ApiResponse::ok(list_organize_presets()))
}

/// 预览按模板整理曲库路径的变更 Diff（严格只读，不修改磁盘文件或数据库）。
///
/// # 参数
/// - `state`：应用共享状态
/// - `payload`：模板、作用范围与冲突策略配置
///
/// # 返回值
/// - `Result<Json<ApiResponse<OrganizePreviewResponse>>, ApiError>`：汇总统计、`plan_hash` 与 Diff 清单
#[utoipa::path(
    post,
    path = "/api/library/organize/preview",
    request_body = OrganizePreviewRequest,
    responses(
        (status = 200, description = "路径整理预览结果", body = crate::api::response::ApiResponse<OrganizePreviewResponse>),
        (status = 400, description = "模板语法无效", body = crate::api::response::ApiResponse<serde_json::Value>),
        (status = 404, description = "指定曲库根目录不存在", body = crate::api::response::ApiResponse<serde_json::Value>),
        (status = 500, description = "预览失败", body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn preview_organize(
    State(state): State<AppState>,
    Json(payload): Json<OrganizePreviewRequest>,
) -> Result<Json<ApiResponse<OrganizePreviewResponse>>, ApiError> {
    let report = preview_library_organize(&state.settings, &payload)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(report)))
}

/// 执行按模板路径整理：成组原子移动音频与同名 Sidecar，并事务更新 SQLite 保持不断链。
///
/// # 参数
/// - `state`：应用共享状态
/// - `payload`：整理参数与可选预览 `expected_plan_hash`
///
/// # 返回值
/// - `Result<Json<ApiResponse<OrganizeApplyResponse>>, ApiError>`：执行结果汇总
#[utoipa::path(
    post,
    path = "/api/library/organize/apply",
    request_body = OrganizeApplyRequest,
    responses(
        (status = 200, description = "路径整理执行结果", body = crate::api::response::ApiResponse<OrganizeApplyResponse>),
        (status = 400, description = "模板语法无效", body = crate::api::response::ApiResponse<serde_json::Value>),
        (status = 403, description = "源或目标目录受只读保护，禁止移动文件", body = crate::api::response::ApiResponse<serde_json::Value>),
        (status = 404, description = "指定曲库根目录不存在", body = crate::api::response::ApiResponse<serde_json::Value>),
        (status = 409, description = "预览计划已过期，请重新预览", body = crate::api::response::ApiResponse<serde_json::Value>),
        (status = 500, description = "执行失败", body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn apply_organize(
    State(state): State<AppState>,
    Json(payload): Json<OrganizeApplyRequest>,
) -> Result<Json<ApiResponse<OrganizeApplyResponse>>, ApiError> {
    let result = apply_library_organize(&state.settings, &payload)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(result)))
}
