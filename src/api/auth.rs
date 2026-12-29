use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::api::error::ApiError;
use crate::api::response::ApiResponse;
use crate::daemon::app::AppState;
use crate::daemon::auth::{
    MEDIA_TICKET_HEADER, SESSION_COOKIE_NAME, SESSION_MAX_AGE_SECS, extract_bearer_token,
    is_authorized, token_matches,
};

/// 鉴权状态查询响应（匿名可访问，用于前端判断是否展示解锁页）。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AuthStatusResponse {
    /// 服务端是否开启鉴权。
    pub auth_enabled: bool,
    /// 当前请求是否已通过认证（含免登、Bearer 或 Cookie）。
    pub authenticated: bool,
}

/// 浏览器登录换取 `HttpOnly` Cookie 的请求体。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CreateAuthSessionRequest {
    /// 个人静态访问令牌（对应 `MELO_API_TOKEN` / `[auth].token`）。
    pub token: String,
}

/// 判断当前请求是否经由 HTTPS 反代（以决定是否追加 `Secure` Cookie 属性）。
pub(crate) fn is_https_request(headers: &HeaderMap) -> bool {
    headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|proto| {
            proto
                .split(',')
                .next()
                .is_some_and(|first| first.trim().eq_ignore_ascii_case("https"))
        })
}

/// 查询当前请求的认证状态（免鉴权入口，避免前端初始化触发噪音 401）。
///
/// # 参数
/// - `state`：应用状态
/// - `headers`：HTTP 请求头
///
/// # 返回值
/// - `Response`：当前认证状态；有效 Bearer 另获 30 分钟媒体及 WS 专用票据（x-melo-media-ticket）。
#[utoipa::path(
    get,
    path = "/api/auth/status",
    operation_id = "auth_status",
    security(()),
    responses(
        (status = 200, description = "认证状态", body = crate::api::response::ApiResponse<AuthStatusResponse>)
    )
)]
pub async fn status(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let auth_enabled = state.settings.auth.enabled;
    let authenticated = is_authorized(&state, &headers);
    let mut response = Json(ApiResponse::ok(AuthStatusResponse {
        auth_enabled,
        authenticated,
    }))
    .into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    // Cookie 模式无需 URL 票据；避免把可读凭证重新暴露给同源 JS。
    if auth_enabled && authenticated && extract_bearer_token(&headers).is_some() {
        let ticket = state.auth_sessions.issue_media_ticket();
        if let Ok(value) = HeaderValue::from_str(&ticket) {
            response.headers_mut().insert(MEDIA_TICKET_HEADER, value);
        }
    }
    response
}

/// 校验个人访问令牌并下发 `HttpOnly; SameSite=Lax` 会话 Cookie。
///
/// 成功后同源浏览器内的 API、`<audio>` 音频流、封面 `<img>` 与 WebSocket 均自动携带 Cookie 鉴权，
/// 不再需要在 URL query 中暴露明文 token。
///
/// # 参数
/// - `state`：应用状态
/// - `headers`：HTTP 请求头（用于识别 HTTPS 反代自动开启 `Secure`）
/// - `request`：包含 token 的请求体
///
/// # 返回值
/// - `Result<Response, ApiError>`：签发 Cookie 的 200 响应或 401
#[utoipa::path(
    post,
    path = "/api/auth/session",
    security(()),
    request_body = CreateAuthSessionRequest,
    responses(
        (status = 200, description = "登录成功并签发会话 Cookie", body = crate::api::response::ApiResponse<AuthStatusResponse>),
        (status = 401, description = "令牌无效")
    )
)]
pub async fn create_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<CreateAuthSessionRequest>,
) -> Result<Response, ApiError> {
    if !state.settings.auth.enabled {
        return Ok(Json(ApiResponse::ok(AuthStatusResponse {
            auth_enabled: false,
            authenticated: true,
        }))
        .into_response());
    }

    if !token_matches(&state.settings.auth, &request.token) {
        return Err(ApiError::unauthorized());
    }

    state.auth_sessions.revoke_cookie(&headers).await;
    let cookie_val = state
        .auth_sessions
        .issue_cookie()
        .await
        .map_err(ApiError::from)?;
    let secure_attr = if is_https_request(&headers) {
        "; Secure"
    } else {
        ""
    };
    let set_cookie = format!(
        "{SESSION_COOKIE_NAME}={cookie_val}; HttpOnly; SameSite=Lax; Path=/; Max-Age={SESSION_MAX_AGE_SECS}{secure_attr}"
    );

    let mut response = (
        StatusCode::OK,
        Json(ApiResponse::ok(AuthStatusResponse {
            auth_enabled: true,
            authenticated: true,
        })),
    )
        .into_response();
    if let Ok(value) = HeaderValue::from_str(&set_cookie) {
        response.headers_mut().append(header::SET_COOKIE, value);
    }
    Ok(response)
}

/// 清除当前浏览器的 `melo_session` 会话 Cookie（登出）。
///
/// # 参数
/// - `state`：应用状态
/// - `headers`：HTTP 请求头
///
/// # 返回值
/// - `Response`：清除 Cookie 的 200 响应
#[utoipa::path(
    delete,
    path = "/api/auth/session",
    security(()),
    responses(
        (status = 200, description = "已清除会话 Cookie", body = crate::api::response::ApiResponse<AuthStatusResponse>)
    )
)]
pub async fn delete_session(State(state): State<AppState>, headers: HeaderMap) -> Response {
    state.auth_sessions.revoke_cookie(&headers).await;
    let secure_attr = if is_https_request(&headers) {
        "; Secure"
    } else {
        ""
    };
    let clear_cookie =
        format!("{SESSION_COOKIE_NAME}=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0{secure_attr}");
    let mut response = (
        StatusCode::OK,
        Json(ApiResponse::ok(AuthStatusResponse {
            auth_enabled: state.settings.auth.enabled,
            authenticated: !state.settings.auth.enabled,
        })),
    )
        .into_response();
    if let Ok(value) = HeaderValue::from_str(&clear_cookie) {
        response.headers_mut().append(header::SET_COOKIE, value);
    }
    response
}
