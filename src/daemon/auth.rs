use std::future::Future;
use std::net::SocketAddr;
use std::time::Duration;

use axum::extract::Request;
use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::{HeaderMap, Method, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use futures_util::SinkExt;

use crate::api::error::ApiError;
use crate::core::config::settings::AuthSettings;
use crate::core::error::{MeloError, MeloResult};
use crate::daemon::app::AppState;

/// 非 loopback 绑定前的鉴权硬校验。
///
/// # 参数
/// - `addr`：最终监听地址
/// - `auth`：鉴权配置
///
/// # 返回值
/// - `MeloResult<()>`：允许绑定时为 `Ok(())`；否则返回可操作的错误信息
pub fn assert_auth_for_bind(addr: SocketAddr, auth: &AuthSettings) -> MeloResult<()> {
    if addr.ip().is_loopback() {
        return Ok(());
    }
    if !auth.enabled || auth.token.trim().is_empty() {
        return Err(MeloError::Message(
            "auth_required_for_non_loopback_bind: set auth.enabled=true and auth.token / MELO_API_TOKEN"
                .to_string(),
        ));
    }
    Ok(())
}

/// 常量时间比较两个字符串，降低时序侧信道风险。
///
/// # 参数
/// - `left`：左侧字符串
/// - `right`：右侧字符串
///
/// # 返回值
/// - `bool`：字节完全相等时为 true
pub fn constant_time_eq(left: &str, right: &str) -> bool {
    let left = left.as_bytes();
    let right = right.as_bytes();
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

/// 从 `Authorization: Bearer <token>` 提取 token。
///
/// # 参数
/// - `headers`：请求头
///
/// # 返回值
/// - `Option<&str>`：解析成功的 token；缺头或格式错误时为 `None`
pub fn extract_bearer_token(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let token = value
        .strip_prefix("Bearer ")
        .or_else(|| value.strip_prefix("bearer "))?;
    let token = token.trim();
    if token.is_empty() { None } else { Some(token) }
}

/// 判断请求是否携带正确 Bearer token。
///
/// # 参数
/// - `auth`：鉴权配置
/// - `headers`：请求头
///
/// # 返回值
/// - `bool`：鉴权关闭或 token 匹配时为 true
pub fn is_authorized(auth: &AuthSettings, headers: &HeaderMap) -> bool {
    if !auth.enabled {
        return true;
    }
    match extract_bearer_token(headers) {
        Some(token) => constant_time_eq(token, auth.token.as_str()),
        None => false,
    }
}

/// HTTP Bearer 鉴权中间件。
///
/// - `auth.enabled=false` 时直接放行
/// - CORS 预检 `OPTIONS` 始终放行
/// - 其余请求要求 `Authorization: Bearer <token>`
///
/// # 参数
/// - `state`：应用状态
/// - `request`：原始请求
/// - `next`：后续中间件
///
/// # 返回值
/// - `Response`：放行后的下游响应，或 401 unauthorized
pub async fn auth_middleware(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    if !state.settings.auth.enabled {
        return next.run(request).await;
    }
    if request.method() == Method::OPTIONS {
        return next.run(request).await;
    }
    if is_authorized(&state.settings.auth, request.headers()) {
        return next.run(request).await;
    }
    ApiError::unauthorized().into_response()
}

/// WebSocket 升级前的鉴权结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WsAuthDecision {
    /// 已通过（鉴权关闭或头/query token 正确）。
    Allow,
    /// 无凭证，等待首帧 `{"type":"auth","token":"..."}`。
    PendingFirstFrame,
    /// 凭证错误，拒绝升级。
    Deny,
}

/// 按优先级解析 WS 凭证：Authorization Bearer → query `token` → 首帧 auth。
///
/// # 参数
/// - `auth`：鉴权配置
/// - `headers`：升级请求头
/// - `query_token`：URL query 中的 token
///
/// # 返回值
/// - `WsAuthDecision`：允许、待首帧或拒绝
fn decide_ws_auth(
    auth: &AuthSettings,
    headers: &HeaderMap,
    query_token: Option<&str>,
) -> WsAuthDecision {
    if !auth.enabled {
        return WsAuthDecision::Allow;
    }
    let expected = auth.token.as_str();
    if let Some(token) = extract_bearer_token(headers) {
        return if constant_time_eq(token, expected) {
            WsAuthDecision::Allow
        } else {
            WsAuthDecision::Deny
        };
    }
    if let Some(token) = query_token.map(str::trim).filter(|t| !t.is_empty()) {
        return if constant_time_eq(token, expected) {
            WsAuthDecision::Allow
        } else {
            WsAuthDecision::Deny
        };
    }
    WsAuthDecision::PendingFirstFrame
}

/// 在升级后 3 秒内等待首帧 auth。
///
/// # 参数
/// - `socket`：已升级的 WebSocket
/// - `expected`：期望 token
///
/// # 返回值
/// - `bool`：鉴权成功为 true；超时/失败时已发送错误并关闭连接
async fn wait_first_frame_auth(socket: &mut WebSocket, expected: &str) -> bool {
    let deadline = tokio::time::sleep(Duration::from_secs(3));
    tokio::pin!(deadline);

    loop {
        tokio::select! {
            _ = &mut deadline => {
                let _ = send_ws_unauthorized(socket).await;
                let _ = socket.close().await;
                return false;
            }
            message = socket.recv() => {
                match message {
                    Some(Ok(Message::Text(text))) => {
                        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
                            let is_auth = value
                                .get("type")
                                .and_then(|item| item.as_str())
                                == Some("auth");
                            let token = value
                                .get("token")
                                .and_then(|item| item.as_str())
                                .unwrap_or("");
                            if is_auth && constant_time_eq(token, expected) {
                                return true;
                            }
                        }
                        let _ = send_ws_unauthorized(socket).await;
                        let _ = socket.close().await;
                        return false;
                    }
                    Some(Ok(Message::Ping(_))) | Some(Ok(Message::Pong(_))) => {}
                    Some(Ok(Message::Close(_))) | None => return false,
                    Some(Ok(_)) => {
                        let _ = send_ws_unauthorized(socket).await;
                        let _ = socket.close().await;
                        return false;
                    }
                    Some(Err(_)) => return false,
                }
            }
        }
    }
}

/// 向 WebSocket 客户端发送 unauthorized 错误帧（不回显 token）。
///
/// # 参数
/// - `socket`：WebSocket 连接
///
/// # 返回值
/// - `Result<(), axum::Error>`：发送结果
async fn send_ws_unauthorized(socket: &mut WebSocket) -> Result<(), axum::Error> {
    let payload = serde_json::json!({
        "type": "error",
        "code": 1401,
        "msg": "unauthorized"
    });
    socket.send(Message::Text(payload.to_string().into())).await
}

/// 按统一语义升级 WebSocket：Bearer → query token → 首帧 auth。
///
/// # 参数
/// - `socket`：升级请求
/// - `state`：应用状态
/// - `headers`：升级请求头
/// - `query_token`：query `token`
/// - `handler`：鉴权通过后的业务流
///
/// # 返回值
/// - `Response`：升级响应或 401
pub fn upgrade_websocket<F, Fut>(
    socket: WebSocketUpgrade,
    state: AppState,
    headers: &HeaderMap,
    query_token: Option<&str>,
    handler: F,
) -> Response
where
    F: FnOnce(WebSocket, AppState) -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    match decide_ws_auth(&state.settings.auth, headers, query_token) {
        WsAuthDecision::Allow => socket.on_upgrade(move |websocket| handler(websocket, state)),
        WsAuthDecision::Deny => ApiError::unauthorized().into_response(),
        WsAuthDecision::PendingFirstFrame => {
            let expected = state.settings.auth.token.clone();
            socket.on_upgrade(move |mut websocket| async move {
                if !wait_first_frame_auth(&mut websocket, &expected).await {
                    return;
                }
                handler(websocket, state).await;
            })
        }
    }
}

#[cfg(test)]
mod tests;
