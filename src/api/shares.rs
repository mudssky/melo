use axum::{
    Extension, Json,
    extract::{Path, State},
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::api::error::ApiError;
use crate::api::response::ApiResponse;
use crate::daemon::app::AppState;
use crate::daemon::auth::AuthPrincipal;
use crate::daemon::authz::is_admin;
use crate::domain::share::{CreateShareInput, ShareScopeKind};

/// 创建分享请求。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct CreateShareRequest {
    /// `library` 或 `playlist`。
    pub scope: String,
    /// playlist 名（scope=playlist 时必填）。
    pub scope_ref: Option<String>,
    /// 有效小时数，默认 24。
    pub ttl_hours: Option<u32>,
    /// 可选标签。
    pub label: Option<String>,
}

/// 创建分享响应（含一次性明文 token）。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct CreateShareResponse {
    /// 公开 id。
    pub id: String,
    /// 明文 token（仅创建时返回）。
    pub token: String,
    /// 建议的分享 URL 片段（host 由客户端拼）。
    pub url_hint: String,
    /// 范围。
    pub scope_kind: String,
    /// 范围引用。
    pub scope_ref: Option<String>,
    /// 过期时间。
    pub expires_at: String,
    /// 标签。
    pub label: Option<String>,
}

/// 列表项（无明文 token）。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct ShareListItem {
    /// 公开 id。
    pub id: String,
    /// 范围。
    pub scope_kind: String,
    /// 范围引用。
    pub scope_ref: Option<String>,
    /// 过期。
    pub expires_at: String,
    /// 撤销时间。
    pub revoked_at: Option<String>,
    /// 创建时间。
    pub created_at: String,
    /// 标签。
    pub label: Option<String>,
    /// 使用次数。
    pub use_count: i64,
}

/// 创建只读分享链接（admin）。
///
/// # 参数
/// - `state`：应用状态
/// - `principal`：主体
/// - `request`：创建体
///
/// # 返回值
/// - `Result<Json<ApiResponse<CreateShareResponse>>, ApiError>`
#[utoipa::path(
    post,
    path = "/api/shares",
    request_body = CreateShareRequest,
    responses(
        (status = 200, description = "创建成功，token 仅此一次", body = crate::api::response::ApiResponse<CreateShareResponse>),
        (status = 401, description = "未认证"),
        (status = 403, description = "无权限")
    )
)]
pub async fn create(
    State(state): State<AppState>,
    Extension(principal): Extension<AuthPrincipal>,
    Json(request): Json<CreateShareRequest>,
) -> Result<Json<ApiResponse<CreateShareResponse>>, ApiError> {
    if !is_admin(principal.role) {
        return Err(ApiError::forbidden());
    }
    let scope = ShareScopeKind::parse(&request.scope)
        .ok_or_else(|| ApiError::invalid_request("share_scope_invalid"))?;
    let ttl_hours = request.ttl_hours.unwrap_or(24).max(1);
    let (record, token) = state
        .shares
        .create(CreateShareInput {
            scope,
            scope_ref: request.scope_ref,
            ttl_hours,
            label: request.label,
        })
        .await
        .map_err(ApiError::from)?;

    let url_hint = format!("/share/{}#token=", record.id);

    Ok(Json(ApiResponse::ok(CreateShareResponse {
        id: record.id,
        token,
        url_hint,
        scope_kind: record.scope_kind,
        scope_ref: record.scope_ref,
        expires_at: record.expires_at,
        label: record.label,
    })))
}

/// 列出分享（admin，无明文）。
///
/// # 参数
/// - `state`：应用状态
/// - `principal`：主体
///
/// # 返回值
/// - `Result<Json<ApiResponse<Vec<ShareListItem>>>, ApiError>`
#[utoipa::path(
    get,
    path = "/api/shares",
    responses(
        (status = 200, description = "分享列表", body = crate::api::response::ApiResponse<Vec<ShareListItem>>),
        (status = 403, description = "无权限")
    )
)]
pub async fn list(
    State(state): State<AppState>,
    Extension(principal): Extension<AuthPrincipal>,
) -> Result<Json<ApiResponse<Vec<ShareListItem>>>, ApiError> {
    if !is_admin(principal.role) {
        return Err(ApiError::forbidden());
    }
    let items = state
        .shares
        .list()
        .await
        .map_err(ApiError::from)?
        .into_iter()
        .map(|r| ShareListItem {
            id: r.id,
            scope_kind: r.scope_kind,
            scope_ref: r.scope_ref,
            expires_at: r.expires_at,
            revoked_at: r.revoked_at,
            created_at: r.created_at,
            label: r.label,
            use_count: r.use_count,
        })
        .collect();
    Ok(Json(ApiResponse::ok(items)))
}

/// 撤销分享（admin）。
///
/// # 参数
/// - `state`：应用状态
/// - `principal`：主体
/// - `id`：公开 id
///
/// # 返回值
/// - `Result<Json<ApiResponse<serde_json::Value>>, ApiError>`
#[utoipa::path(
    delete,
    path = "/api/shares/{id}",
    params(("id" = String, Path, description = "分享公开 id")),
    responses(
        (status = 200, description = "已撤销", body = crate::api::response::ApiResponse<serde_json::Value>),
        (status = 404, description = "不存在")
    )
)]
pub async fn revoke(
    State(state): State<AppState>,
    Extension(principal): Extension<AuthPrincipal>,
    Path(id): Path<String>,
) -> Result<Json<ApiResponse<serde_json::Value>>, ApiError> {
    if !is_admin(principal.role) {
        return Err(ApiError::forbidden());
    }
    let ok = state.shares.revoke(&id).await.map_err(ApiError::from)?;
    if !ok {
        return Err(ApiError::invalid_request("share_not_found"));
    }
    Ok(Json(ApiResponse::ok(
        serde_json::json!({ "id": id, "revoked": true }),
    )))
}
