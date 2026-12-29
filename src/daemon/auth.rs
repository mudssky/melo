use std::collections::HashMap;
use std::future::Future;
use std::net::SocketAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::extract::Request;
use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::{HeaderMap, Method, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use futures_util::SinkExt;
use uuid::Uuid;

use crate::api::error::ApiError;
use crate::core::config::settings::AuthSettings;
use crate::core::error::{MeloError, MeloResult};
use crate::daemon::app::AppState;

/// 浏览器同源会话 Cookie 名称（HttpOnly; SameSite=Lax，避免在 `<audio>`/`<img>`/WS URL 中暴露明文 token）。
pub const SESSION_COOKIE_NAME: &str = "melo_session";

pub(crate) const SESSION_MAX_AGE_SECS: u64 = 30 * 24 * 60 * 60;
pub(crate) const MEDIA_TICKET_HEADER: &str = "x-melo-media-ticket";
const MEDIA_TTL_SECS: u64 = 60 * 30;

/// 按 daemon 实例隔离，重启或令牌轮换时作废；票据和浏览器会话分库存储，不能换用。
#[derive(Default)]
pub(crate) struct AuthSessions {
    cookies: Grants,
    media: Grants,
}

#[derive(Default)]
struct Grants(Mutex<HashMap<String, Instant>>);

impl Grants {
    fn issue(&self, ttl_secs: u64) -> String {
        let mut grants = self.0.lock().unwrap_or_else(|poison| poison.into_inner());
        let now = Instant::now();
        grants.retain(|_, expiry| *expiry > now);
        if grants.len() >= 1024
            && let Some(oldest) = grants
                .iter()
                .min_by_key(|(_, expiry)| **expiry)
                .map(|(id, _)| id.clone())
        {
            grants.remove(&oldest);
        }
        let id = Uuid::new_v4().simple().to_string();
        grants.insert(id.clone(), now + Duration::from_secs(ttl_secs));
        id
    }

    fn valid(&self, id: &str) -> bool {
        self.0
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .get(id)
            .is_some_and(|expiry| *expiry > Instant::now())
    }
}

impl AuthSessions {
    pub(crate) fn issue_cookie(&self) -> String {
        self.cookies.issue(SESSION_MAX_AGE_SECS)
    }

    pub(crate) fn issue_media_ticket(&self) -> String {
        self.media.issue(MEDIA_TTL_SECS)
    }

    pub(crate) fn revoke_cookie(&self, headers: &HeaderMap) {
        if let Some(id) = extract_session_cookie(headers) {
            self.cookies
                .0
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .remove(id);
        }
    }
}

/// 从 `Cookie` 请求头提取 `melo_session` 的值。
///
/// # 参数
/// - `headers`：HTTP 请求头
///
/// # 返回值
/// - `Option<&str>`：存在且非空时返回 Cookie 值
pub fn extract_session_cookie(headers: &HeaderMap) -> Option<&str> {
    for raw in headers.get_all(header::COOKIE) {
        let Ok(text) = raw.to_str() else {
            continue;
        };
        for pair in text.split(';') {
            let pair = pair.trim();
            if let Some((key, val)) = pair.split_once('=')
                && key.trim() == SESSION_COOKIE_NAME
            {
                let val = val.trim();
                if !val.is_empty() {
                    return Some(val);
                }
            }
        }
    }
    None
}

/// 插入 request extensions 的个人鉴权主体。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthPrincipal {
    /// 是否通过了开启状态的鉴权校验（用于 `/api/system/me` 展示）。
    pub authenticated: bool,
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

/// 校验客户端出示的 token 是否与个人静态 token 匹配。
///
/// # 参数
/// - `auth`：鉴权配置
/// - `presented`：客户端出示的 token
///
/// # 返回值
/// - `bool`：匹配成功时为 true
pub fn token_matches(auth: &AuthSettings, presented: &str) -> bool {
    let presented = presented.trim();
    !presented.is_empty()
        && !auth.token.trim().is_empty()
        && constant_time_eq(presented, auth.token.trim())
}

/// HTTP 和文档入口共用的认证；显式 Authorization 无效时不隐式降级。
pub(crate) fn is_authorized(state: &AppState, headers: &HeaderMap) -> bool {
    authorize(&state.settings.auth, &state.auth_sessions, headers, None)
}

fn authorize(
    auth: &AuthSettings,
    sessions: &AuthSessions,
    headers: &HeaderMap,
    ticket: Option<&str>,
) -> bool {
    if !auth.enabled {
        return true;
    }
    if headers.contains_key(header::AUTHORIZATION) {
        return extract_bearer_token(headers).is_some_and(|token| token_matches(auth, token));
    }
    extract_session_cookie(headers).is_some_and(|id| sessions.cookies.valid(id))
        || ticket.is_some_and(|id| sessions.media.valid(id))
}

/// 媒体票据仅允许 GET/HEAD 两条二进制资源路由，不可用于普通 API 或写操作。
fn media_query(request: &Request) -> Option<String> {
    if !matches!(*request.method(), Method::GET | Method::HEAD) {
        return None;
    }
    let path = request.uri().path().strip_prefix("/api/library/songs/")?;
    let (id, kind) = path.split_once('/')?;
    if !matches!(kind, "stream" | "artwork") || id.parse::<i64>().is_err() {
        return None;
    }
    extract_query_token(request.uri())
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
fn from_hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// 个人单 Token HTTP 鉴权中间件。
///
/// - `auth.enabled = false` 时放行（本机 loopback 默认模式）
/// - CORS 预检 `OPTIONS` 始终放行
/// - `auth.enabled = true` 且凭证不匹配时返回 401
///
/// # 参数
/// - `state`：应用状态
/// - `request`：原始请求
/// - `next`：后续中间件
///
/// # 返回值
/// - `Response`：放行后的下游响应或 401
pub async fn auth_middleware(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Response {
    if request.method() == Method::OPTIONS {
        return next.run(request).await;
    }

    let query_token = media_query(&request);
    if !authorize(
        &state.settings.auth,
        &state.auth_sessions,
        request.headers(),
        query_token.as_deref(),
    ) {
        return ApiError::unauthorized().into_response();
    }

    request.extensions_mut().insert(AuthPrincipal {
        authenticated: true,
    });
    next.run(request).await
}

/// WebSocket 升级前的鉴权结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WsAuthDecision {
    /// 已通过（鉴权关闭或头/媒体票据 正确）。
    Allow,
    /// 无凭证，等待首帧 `{"type":"auth","token":"..."}`。
    PendingFirstFrame,
    /// 凭证错误，拒绝升级。
    Deny,
}

/// 按优先级解析 WS 凭证：Authorization Bearer → `melo_session` Cookie → query 媒体票据 → 首帧 auth。
fn decide_ws_auth(state: &AppState, headers: &HeaderMap, ticket: Option<&str>) -> WsAuthDecision {
    if authorize(&state.settings.auth, &state.auth_sessions, headers, ticket) {
        WsAuthDecision::Allow
    } else if headers.contains_key(header::AUTHORIZATION) || ticket.is_some() {
        WsAuthDecision::Deny
    } else {
        WsAuthDecision::PendingFirstFrame
    }
}

/// 向 WebSocket 客户端发送 unauthorized 错误帧（不回显 token）。
async fn send_ws_unauthorized(socket: &mut WebSocket) -> Result<(), axum::Error> {
    let payload = serde_json::json!({
        "type": "error",
        "code": 1401,
        "msg": "unauthorized"
    });
    socket.send(Message::Text(payload.to_string().into())).await
}

/// 按统一语义升级 WebSocket：Bearer → 媒体票据 → 首帧 auth。
///
/// # 参数
/// - `socket`：升级请求
/// - `state`：应用状态
/// - `headers`：升级请求头
/// - `query_token`：query 媒体票据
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
    let socket = socket.max_message_size(8192).max_frame_size(8192);
    match decide_ws_auth(&state, headers, query_token) {
        WsAuthDecision::Allow => socket.on_upgrade(move |websocket| handler(websocket, state)),
        WsAuthDecision::Deny => ApiError::unauthorized().into_response(),
        WsAuthDecision::PendingFirstFrame => socket.on_upgrade(move |mut websocket| async move {
            let Some(token) = wait_first_frame_token(&mut websocket).await else {
                return;
            };
            if token_matches(&state.settings.auth, &token) {
                handler(websocket, state).await;
            } else {
                let _ = send_ws_unauthorized(&mut websocket).await;
                let _ = websocket.close().await;
            }
        }),
    }
}

/// 等待首帧 auth 并返回 token 明文；失败时已关闭连接。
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
