use std::collections::HashMap;
use std::future::Future;
use std::net::SocketAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::extract::Request;
use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::{HeaderMap, Method, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use futures_util::SinkExt;
use sha2::{Digest, Sha256};
use sqlx::Row;
use uuid::Uuid;

use crate::api::error::ApiError;
use crate::core::config::settings::AuthSettings;
use crate::core::db::connection::DbPool;
use crate::core::error::{MeloError, MeloResult};
use crate::daemon::app::AppState;

/// 浏览器同源会话 Cookie 名称（HttpOnly; SameSite=Lax，避免在 `<audio>`/`<img>`/WS URL 中暴露明文 token）。
pub const SESSION_COOKIE_NAME: &str = "melo_session";

pub(crate) const SESSION_MAX_AGE_SECS: u64 = 30 * 24 * 60 * 60;
pub(crate) const MEDIA_TICKET_HEADER: &str = "x-melo-media-ticket";
const MEDIA_TTL_SECS: u64 = 60 * 30;
const MAX_ACTIVE_GRANTS: usize = 1024;

/// 计算带域分离前缀的 SHA-256 十六进制摘要。
fn sha256_hex(prefix: &[u8], value: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(prefix);
    hasher.update(value.as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

/// 将浏览器 Cookie 中的随机会话 ID 摘要为数据库/内存键（数据库不存明文会话 ID）。
fn hash_session_id(session_id: &str) -> String {
    sha256_hex(b"melo-session-id-v1:", session_id.trim())
}

/// 计算当前静态令牌的指纹（用于在 `MELO_API_TOKEN` 轮换时自动作废历史持久化会话）。
fn token_fingerprint(token: &str) -> String {
    sha256_hex(b"melo-token-fp-v1:", token.trim())
}

/// 返回当前 Unix 秒级时间戳。
fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

struct PersistentCookieStore {
    pool: DbPool,
    token_fp: String,
}

/// 浏览器持久会话与短期媒体票据存储。
///
/// - `cookies`：30 天浏览器会话，支持 SQLite 持久化（重启保留、登出即吊销、令牌轮换自动失效）；
/// - `media`：30 分钟只读媒体/WS 短期票据，仅驻留内存且与浏览器会话分库隔离，不可互换。
#[derive(Default)]
pub(crate) struct AuthSessions {
    cookies: CookieGrants,
    media: Grants,
    persistence: Option<PersistentCookieStore>,
}

#[derive(Default)]
struct CookieGrants(Mutex<HashMap<String, u64>>);

impl CookieGrants {
    fn insert(&self, session_hash: String, expires_at: u64, now_secs: u64) -> Vec<String> {
        let mut grants = self.0.lock().unwrap_or_else(|poison| poison.into_inner());
        grants.retain(|_, expiry| *expiry > now_secs);
        let mut evicted = Vec::new();
        while grants.len() >= MAX_ACTIVE_GRANTS {
            let Some(oldest) = grants
                .iter()
                .min_by_key(|(_, expiry)| **expiry)
                .map(|(id, _)| id.clone())
            else {
                break;
            };
            grants.remove(&oldest);
            evicted.push(oldest);
        }
        grants.insert(session_hash, expires_at);
        evicted
    }

    fn valid(&self, raw_id: &str) -> bool {
        let now_secs = unix_now_secs();
        let hash = hash_session_id(raw_id);
        self.0
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .get(&hash)
            .is_some_and(|expiry| *expiry > now_secs)
    }

    fn remove(&self, session_hash: &str) {
        self.0
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .remove(session_hash);
    }
}

#[derive(Default)]
struct Grants(Mutex<HashMap<String, Instant>>);

impl Grants {
    fn issue(&self, ttl_secs: u64) -> String {
        let mut grants = self.0.lock().unwrap_or_else(|poison| poison.into_inner());
        let now = Instant::now();
        grants.retain(|_, expiry| *expiry > now);
        if grants.len() >= MAX_ACTIVE_GRANTS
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
    /// 从 SQLite 恢复未过期且匹配当前 `auth.token` 指纹的浏览器会话。
    ///
    /// - 过期会话与旧令牌签发的会话在启动时自动清理；
    /// - 鉴权关闭或令牌为空时不恢复任何会话。
    ///
    /// # 参数
    /// - `pool`：共享 SQLite 连接池
    /// - `auth`：当前鉴权配置
    ///
    /// # 返回值
    /// - `MeloResult<Self>`：已恢复持久化会话的认证存储
    pub(crate) async fn load_persistent(pool: DbPool, auth: &AuthSettings) -> MeloResult<Self> {
        if !auth.enabled || auth.token.trim().is_empty() {
            return Ok(Self::default());
        }

        let token_fp = token_fingerprint(&auth.token);
        let now_secs = unix_now_secs();
        let now_i64 = i64::try_from(now_secs).unwrap_or(i64::MAX);

        // 清理已过期或令牌轮换前的历史会话，确保更换 MELO_API_TOKEN 后旧会话立即失效。
        sqlx::query("DELETE FROM auth_sessions WHERE expires_at <= ? OR token_fingerprint != ?")
            .bind(now_i64)
            .bind(&token_fp)
            .execute(&pool)
            .await
            .map_err(|err| MeloError::Message(format!("auth_sessions_prune_failed: {err}")))?;

        let rows = sqlx::query(
            "SELECT session_hash, expires_at
             FROM auth_sessions
             WHERE token_fingerprint = ? AND expires_at > ?
             ORDER BY expires_at DESC
             LIMIT ?",
        )
        .bind(&token_fp)
        .bind(now_i64)
        .bind(i64::try_from(MAX_ACTIVE_GRANTS).unwrap_or(1024))
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(format!("auth_sessions_load_failed: {err}")))?;

        let mut map = HashMap::with_capacity(rows.len());
        for row in rows {
            let hash: String = row
                .try_get("session_hash")
                .map_err(|err| MeloError::Message(err.to_string()))?;
            let expires_at: i64 = row
                .try_get("expires_at")
                .map_err(|err| MeloError::Message(err.to_string()))?;
            if let Ok(expiry) = u64::try_from(expires_at) {
                map.insert(hash, expiry);
            }
        }

        Ok(Self {
            cookies: CookieGrants(Mutex::new(map)),
            media: Grants::default(),
            persistence: Some(PersistentCookieStore { pool, token_fp }),
        })
    }

    /// 签发新的浏览器会话 Cookie，并在启用数据库持久化时同步写入 `auth_sessions` 表。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<String>`：写入 `Set-Cookie` 的随机会话令牌
    pub(crate) async fn issue_cookie(&self) -> MeloResult<String> {
        let now_secs = unix_now_secs();
        let expires_at = now_secs.saturating_add(SESSION_MAX_AGE_SECS);
        let raw_id = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        let session_hash = hash_session_id(&raw_id);

        if let Some(store) = &self.persistence {
            let now_text = crate::core::db::now_text();
            let now_i64 = i64::try_from(now_secs).unwrap_or(i64::MAX);
            let expires_i64 = i64::try_from(expires_at).unwrap_or(i64::MAX);
            sqlx::query(
                "INSERT OR REPLACE INTO auth_sessions
                 (session_hash, token_fingerprint, expires_at, created_at)
                 VALUES (?, ?, ?, ?)",
            )
            .bind(&session_hash)
            .bind(&store.token_fp)
            .bind(expires_i64)
            .bind(&now_text)
            .execute(&store.pool)
            .await
            .map_err(|err| MeloError::Message(format!("auth_session_persist_failed: {err}")))?;

            let _ = sqlx::query("DELETE FROM auth_sessions WHERE expires_at <= ?")
                .bind(now_i64)
                .execute(&store.pool)
                .await;
        }

        let evicted = self.cookies.insert(session_hash, expires_at, now_secs);
        if let Some(store) = &self.persistence {
            for hash in evicted {
                let _ = sqlx::query("DELETE FROM auth_sessions WHERE session_hash = ?")
                    .bind(&hash)
                    .execute(&store.pool)
                    .await;
            }
        }

        Ok(raw_id)
    }

    pub(crate) fn issue_media_ticket(&self) -> String {
        self.media.issue(MEDIA_TTL_SECS)
    }

    /// 立即吊销当前请求头中的浏览器会话 Cookie（内存与 SQLite 同步删除）。
    ///
    /// # 参数
    /// - `headers`：HTTP 请求头
    ///
    /// # 返回值
    /// - 无
    pub(crate) async fn revoke_cookie(&self, headers: &HeaderMap) {
        if let Some(id) = extract_session_cookie(headers) {
            let session_hash = hash_session_id(id);
            self.cookies.remove(&session_hash);
            if let Some(store) = &self.persistence
                && let Err(err) = sqlx::query("DELETE FROM auth_sessions WHERE session_hash = ?")
                    .bind(&session_hash)
                    .execute(&store.pool)
                    .await
            {
                tracing::warn!(
                    target: "melo::daemon::auth",
                    error = %err,
                    "failed to delete revoked auth session from sqlite"
                );
            }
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
