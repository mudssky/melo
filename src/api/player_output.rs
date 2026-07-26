use std::time::{Duration, Instant};

use axum::http::HeaderMap;
use axum::{Json, extract::State};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::api::error::ApiError;
use crate::api::playback_scope::optional_client_id;
use crate::api::response::ApiResponse;
use crate::daemon::app::AppState;
use crate::domain::player::output_lock::OutputLockView;

/// 申请出声控制权请求。
#[derive(Debug, Default, Deserialize, ToSchema)]
pub struct OutputAcquireRequest {
    /// 可选展示名。
    pub name: Option<String>,
}

/// 出声锁状态响应。
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct OutputLockStatusResponse {
    /// 持有者 client_id。
    pub holder_client_id: Option<String>,
    /// 持有者展示名。
    pub holder_name: Option<String>,
    /// 剩余租约毫秒。
    pub expires_in_ms: Option<u64>,
    /// 是否允许 steal。
    pub allow_steal: bool,
}

impl From<OutputLockView> for OutputLockStatusResponse {
    fn from(view: OutputLockView) -> Self {
        Self {
            holder_client_id: view.holder.as_ref().map(|h| h.client_id.clone()),
            holder_name: view.holder.and_then(|h| h.name),
            expires_in_ms: view.expires_in_ms,
            allow_steal: view.allow_steal,
        }
    }
}

/// 读取当前出声锁配置 TTL。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Duration`：租约时长；0 表示禁用（调用方仍可查询状态）
fn lock_ttl(state: &AppState) -> Duration {
    Duration::from_secs(state.settings.player.output_lock_ttl_secs)
}

/// 是否允许 steal。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `bool`
fn allow_steal(state: &AppState) -> bool {
    state.settings.player.output_allow_steal
}

/// 要求请求携带 client_id（锁 API）。
///
/// # 参数
/// - `headers`：请求头
///
/// # 返回值
/// - `Result<String, ApiError>`
fn require_client_id(headers: &HeaderMap) -> Result<String, ApiError> {
    optional_client_id(headers)?
        .ok_or_else(|| ApiError::invalid_request("missing_x_melo_client_id_for_output_lock"))
}

/// 查询出声锁状态。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Json<ApiResponse<OutputLockStatusResponse>>`
#[utoipa::path(
    get,
    path = "/api/player/output/status",
    responses(
        (status = 200, body = crate::api::response::ApiResponse<OutputLockStatusResponse>)
    )
)]
pub async fn output_status(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<OutputLockStatusResponse>>, ApiError> {
    let view = state
        .output_lock
        .status(Instant::now(), allow_steal(&state))
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(view.into())))
}

/// 申请或续租出声控制权。
///
/// # 参数
/// - `state`：应用状态
/// - `headers`：须含 `X-Melo-Client-Id`
/// - `request`：可选 name
///
/// # 返回值
/// - `Json<ApiResponse<OutputLockStatusResponse>>`
#[utoipa::path(
    post,
    path = "/api/player/output/acquire",
    request_body = OutputAcquireRequest,
    responses(
        (status = 200, body = crate::api::response::ApiResponse<OutputLockStatusResponse>),
        (status = 409, body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn output_acquire(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<OutputAcquireRequest>,
) -> Result<Json<ApiResponse<OutputLockStatusResponse>>, ApiError> {
    let client_id = require_client_id(&headers)?;
    let ttl = lock_ttl(&state);
    if ttl.is_zero() {
        return Err(ApiError::invalid_request("output_lock_disabled"));
    }
    let view = state
        .output_lock
        .acquire(
            &client_id,
            request.name,
            Instant::now(),
            ttl,
            allow_steal(&state),
        )
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(view.into())))
}

/// 释放出声控制权。
///
/// # 参数
/// - `state`：应用状态
/// - `headers`：须含持有者 client_id
///
/// # 返回值
/// - `Json<ApiResponse<OutputLockStatusResponse>>`
#[utoipa::path(
    post,
    path = "/api/player/output/release",
    responses(
        (status = 200, body = crate::api::response::ApiResponse<OutputLockStatusResponse>),
        (status = 409, body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn output_release(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<ApiResponse<OutputLockStatusResponse>>, ApiError> {
    let client_id = require_client_id(&headers)?;
    let view = state
        .output_lock
        .release(&client_id, Instant::now(), allow_steal(&state))
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(view.into())))
}

/// 心跳续租。
///
/// # 参数
/// - `state`：应用状态
/// - `headers`：持有者 client_id
///
/// # 返回值
/// - `Json<ApiResponse<OutputLockStatusResponse>>`
#[utoipa::path(
    post,
    path = "/api/player/output/heartbeat",
    responses(
        (status = 200, body = crate::api::response::ApiResponse<OutputLockStatusResponse>),
        (status = 409, body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn output_heartbeat(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<ApiResponse<OutputLockStatusResponse>>, ApiError> {
    let client_id = require_client_id(&headers)?;
    let ttl = lock_ttl(&state);
    if ttl.is_zero() {
        return Err(ApiError::invalid_request("output_lock_disabled"));
    }
    let view = state
        .output_lock
        .heartbeat(&client_id, Instant::now(), ttl, allow_steal(&state))
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(view.into())))
}

/// 强制接管出声控制权。
///
/// # 参数
/// - `state`：应用状态
/// - `headers`：新持有者 client_id
/// - `request`：可选 name
///
/// # 返回值
/// - `Json<ApiResponse<OutputLockStatusResponse>>`
#[utoipa::path(
    post,
    path = "/api/player/output/steal",
    request_body = OutputAcquireRequest,
    responses(
        (status = 200, body = crate::api::response::ApiResponse<OutputLockStatusResponse>),
        (status = 403, body = crate::api::response::ApiResponse<serde_json::Value>),
        (status = 409, body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn output_steal(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<OutputAcquireRequest>,
) -> Result<Json<ApiResponse<OutputLockStatusResponse>>, ApiError> {
    let client_id = require_client_id(&headers)?;
    let ttl = lock_ttl(&state);
    if ttl.is_zero() {
        return Err(ApiError::invalid_request("output_lock_disabled"));
    }
    let view = state
        .output_lock
        .steal(
            &client_id,
            request.name,
            Instant::now(),
            ttl,
            allow_steal(&state),
        )
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(view.into())))
}
