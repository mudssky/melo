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
use serde::{Deserialize, Serialize};

use crate::api::error::ApiError;
use crate::core::config::settings::AuthSettings;
use crate::core::error::{MeloError, MeloResult};
use crate::daemon::app::AppState;
use crate::daemon::authz::{is_admin, requires_admin};

/// 鉴权角色：admin 全权；listener 读库/听控。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthRole {
    /// 主人：扫库、整理、歌单写、关机等。
    Admin,
    /// 访客：库读、stream、有限播放控制。
    Listener,
}

impl AuthRole {
    /// 稳定字符串（API / OpenAPI）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `&'static str`：`admin` 或 `listener`
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Admin => "admin",
            Self::Listener => "listener",
        }
    }
}

/// 插入 request extensions 的当前主体。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthPrincipal {
    /// 解析到的角色。
    pub role: AuthRole,
    /// 分享链主体（若以 share token 认证）。
    pub share: Option<SharePrincipal>,
}

/// 分享链注入的 scope 信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharePrincipal {
    /// 分享公开 id。
    pub id: String,
    /// `library` 或 `playlist`。
    pub scope_kind: String,
    /// playlist 名。
    pub scope_ref: Option<String>,
}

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

/// 将 presented token 解析为角色；admin 优先于 listener。
///
/// # 参数
/// - `auth`：鉴权配置
/// - `presented`：客户端出示的 token
///
/// # 返回值
/// - `Option<AuthRole>`：匹配成功时的角色
pub fn resolve_role(auth: &AuthSettings, presented: &str) -> Option<AuthRole> {
    let presented = presented.trim();
    if presented.is_empty() {
        return None;
    }
    // admin 优先：两 token 相同时按 admin 处理。
    if !auth.token.is_empty() && constant_time_eq(presented, auth.token.as_str()) {
        return Some(AuthRole::Admin);
    }
    if !auth.listener_token.is_empty() && constant_time_eq(presented, auth.listener_token.as_str())
    {
        return Some(AuthRole::Listener);
    }
    None
}

/// 从 headers / query 解析角色。
///
/// # 参数
/// - `auth`：鉴权配置
/// - `headers`：请求头
/// - `query_token`：URL query token
///
/// # 返回值
/// - `Option<AuthRole>`：鉴权关闭时返回 `Some(Admin)`；开启时匹配 token 才返回
pub fn resolve_role_from_request(
    auth: &AuthSettings,
    headers: &HeaderMap,
    query_token: Option<&str>,
) -> Option<AuthRole> {
    if !auth.enabled {
        return Some(AuthRole::Admin);
    }
    if let Some(token) = extract_bearer_token(headers) {
        return resolve_role(auth, token);
    }
    if let Some(token) = query_token.map(str::trim).filter(|t| !t.is_empty()) {
        return resolve_role(auth, token);
    }
    None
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
    is_authorized_with_query(auth, headers, None)
}

/// 判断请求是否携带正确凭证（Bearer 或 query `token`）。
///
/// HTMLAudio / 部分代理无法自定义 Authorization 时，允许 `?token=` 与 Bearer 同等效力。
///
/// # 参数
/// - `auth`：鉴权配置
/// - `headers`：请求头
/// - `query_token`：URL query 中的 token（已解码）
///
/// # 返回值
/// - `bool`：鉴权关闭或 token 匹配时为 true
pub fn is_authorized_with_query(
    auth: &AuthSettings,
    headers: &HeaderMap,
    query_token: Option<&str>,
) -> bool {
    resolve_role_from_request(auth, headers, query_token).is_some()
}

/// 从 URI query 中提取 `token` 参数（支持基础 percent-decode）。
///
/// # 参数
/// - `uri`：请求 URI
///
/// # 返回值
/// - `Option<String>`：存在且非空时返回
pub fn extract_query_token(uri: &axum::http::Uri) -> Option<String> {
    let query = uri.query()?;
    for pair in query.split('&') {
        let mut parts = pair.splitn(2, '=');
        let key = parts.next().unwrap_or("");
        if key != "token" {
            continue;
        }
        let raw = parts.next().unwrap_or("");
        let decoded = percent_decode_query_component(raw);
        let token = decoded.trim();
        if !token.is_empty() {
            return Some(token.to_string());
        }
    }
    None
}

/// 基础 query 组件解码（`+` → 空格，`%HH` 十六进制）。
///
/// # 参数
/// - `input`：原始 query 值
///
/// # 返回值
/// - `String`：解码后字符串；非法序列时回退原文
fn percent_decode_query_component(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hi = from_hex_digit(bytes[i + 1]);
                let lo = from_hex_digit(bytes[i + 2]);
                if let (Some(h), Some(l)) = (hi, lo) {
                    out.push((h << 4) | l);
                    i += 3;
                } else {
                    out.push(bytes[i]);
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_string())
}

/// 解析单个十六进制半字节。
///
/// # 参数
/// - `byte`：ASCII 十六进制字符
///
/// # 返回值
/// - `Option<u8>`：0..=15
fn from_hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// HTTP Bearer 鉴权 + 角色扩展 + admin 路由表。
///
/// - `auth.enabled=false` 时放行并注入 `Admin`
/// - CORS 预检 `OPTIONS` 始终放行
/// - 未认证 → 401；已认证但无权限 → 403
///
/// # 参数
/// - `state`：应用状态
/// - `request`：原始请求
/// - `next`：后续中间件
///
/// # 返回值
/// - `Response`：放行后的下游响应，或 401/403
pub async fn auth_middleware(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Response {
    if request.method() == Method::OPTIONS {
        return next.run(request).await;
    }

    let query_token = extract_query_token(request.uri());
    let presented = extract_bearer_token(request.headers())
        .map(|s| s.to_string())
        .or(query_token);

    let principal = match resolve_principal(&state, presented.as_deref()).await {
        Ok(Some(p)) => p,
        Ok(None) => return ApiError::unauthorized().into_response(),
        Err(_) => return ApiError::unauthorized().into_response(),
    };

    if requires_admin(request.method(), request.uri().path()) && !is_admin(principal.role) {
        return ApiError::forbidden().into_response();
    }

    if let Some(share) = principal.share.as_ref()
        && let Err(err) =
            crate::daemon::authz::enforce_share_scope(share, request.method(), request.uri().path())
    {
        return err.into_response();
    }

    // playlist scope 的 stream 成员校验在 handler 侧；此处拦明显越权 path
    request.extensions_mut().insert(principal);
    next.run(request).await
}

/// 解析静态 token 或有效 share token。
///
/// # 参数
/// - `state`：应用状态
/// - `presented`：Bearer/query 明文
///
/// # 返回值
/// - `MeloResult<Option<AuthPrincipal>>`：None 表示未认证
async fn resolve_principal(
    state: &AppState,
    presented: Option<&str>,
) -> MeloResult<Option<AuthPrincipal>> {
    let auth = &state.settings.auth;
    if let Some(token) = presented.map(str::trim).filter(|t| !t.is_empty()) {
        if let Some(role) = resolve_role(auth, token) {
            return Ok(Some(AuthPrincipal { role, share: None }));
        }
        if let Some(share) = state.shares.find_valid_by_token(token).await? {
            return Ok(Some(AuthPrincipal {
                role: AuthRole::Listener,
                share: Some(SharePrincipal {
                    id: share.id,
                    scope_kind: share.scope.as_str().to_string(),
                    scope_ref: share.scope_ref,
                }),
            }));
        }
        // 有出示凭证但全不匹配
        if auth.enabled {
            return Ok(None);
        }
    }
    if !auth.enabled {
        return Ok(Some(AuthPrincipal {
            role: AuthRole::Admin,
            share: None,
        }));
    }
    Ok(None)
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
    if let Some(token) = extract_bearer_token(headers) {
        return if resolve_role(auth, token).is_some() {
            WsAuthDecision::Allow
        } else {
            WsAuthDecision::Deny
        };
    }
    if let Some(token) = query_token.map(str::trim).filter(|t| !t.is_empty()) {
        return if resolve_role(auth, token).is_some() {
            WsAuthDecision::Allow
        } else {
            WsAuthDecision::Deny
        };
    }
    WsAuthDecision::PendingFirstFrame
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
    // 静态 token 快速路径；否则升级后异步解析 share / 首帧。
    match decide_ws_auth(&state.settings.auth, headers, query_token) {
        WsAuthDecision::Allow => {
            if let Some(client_id) = crate::api::playback_scope::optional_client_id(headers)
                .ok()
                .flatten()
            {
                let ua_short = headers
                    .get(header::USER_AGENT)
                    .and_then(|value| value.to_str().ok())
                    .map(|ua| {
                        let trimmed = ua.trim();
                        if trimmed.chars().count() <= 64 {
                            trimmed.to_string()
                        } else {
                            trimmed.chars().take(64).collect()
                        }
                    });
                state
                    .presence
                    .hello(&client_id, None, None, ua_short, std::time::Instant::now());
            }
            socket.on_upgrade(move |websocket| handler(websocket, state))
        }
        WsAuthDecision::Deny => {
            // 可能是 share token：升级后用 resolve_principal 再判
            let presented = extract_bearer_token(headers)
                .map(|s| s.to_string())
                .or_else(|| query_token.map(|s| s.to_string()));
            socket.on_upgrade(move |mut websocket| async move {
                match resolve_principal(&state, presented.as_deref()).await {
                    Ok(Some(_)) => handler(websocket, state).await,
                    _ => {
                        let _ = send_ws_unauthorized(&mut websocket).await;
                        let _ = websocket.close().await;
                    }
                }
            })
        }
        WsAuthDecision::PendingFirstFrame => socket.on_upgrade(move |mut websocket| async move {
            let token = wait_first_frame_token(&mut websocket).await;
            let Some(token) = token else {
                return;
            };
            match resolve_principal(&state, Some(&token)).await {
                Ok(Some(_)) => handler(websocket, state).await,
                _ => {
                    let _ = send_ws_unauthorized(&mut websocket).await;
                    let _ = websocket.close().await;
                }
            }
        }),
    }
}

/// 等待首帧 auth 并返回 token 明文；失败时已关闭连接。
///
/// # 参数
/// - `socket`：WebSocket
///
/// # 返回值
/// - `Option<String>`：token
async fn wait_first_frame_token(socket: &mut WebSocket) -> Option<String> {
    let deadline = tokio::time::sleep(Duration::from_secs(3));
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            _ = &mut deadline => {
                let _ = send_ws_unauthorized(socket).await;
                let _ = socket.close().await;
                return None;
            }
            message = socket.recv() => {
                match message {
                    Some(Ok(Message::Text(text))) => {
                        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
                            let is_auth = value.get("type").and_then(|i| i.as_str()) == Some("auth");
                            let token = value.get("token").and_then(|i| i.as_str()).unwrap_or("").to_string();
                            if is_auth && !token.is_empty() {
                                return Some(token);
                            }
                        }
                        let _ = send_ws_unauthorized(socket).await;
                        let _ = socket.close().await;
                        return None;
                    }
                    Some(Ok(Message::Ping(_))) | Some(Ok(Message::Pong(_))) => {}
                    Some(Ok(Message::Close(_))) | None => return None,
                    Some(Ok(_)) => {
                        let _ = send_ws_unauthorized(socket).await;
                        let _ = socket.close().await;
                        return None;
                    }
                    Some(Err(_)) => return None,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
