use axum::http::Method;

use crate::api::error::ApiError;
use crate::daemon::auth::{AuthRole, SharePrincipal};

/// 鉴权角色是否具备管理能力。
///
/// # 参数
/// - `role`：当前请求角色
///
/// # 返回值
/// - `bool`：admin 为 true
pub fn is_admin(role: AuthRole) -> bool {
    matches!(role, AuthRole::Admin)
}

/// 判断该 HTTP 方法 + 路径是否要求 admin（listener/share 将收到 403）。
///
/// 表驱动集中点：读库/stream/播放控制对 listener 放行；扫库、整理、歌单写、关机、分享管理等仅 admin。
///
/// # 参数
/// - `method`：HTTP 方法
/// - `path`：请求 path（不含 query）
///
/// # 返回值
/// - `bool`：true 表示仅 admin
pub fn requires_admin(method: &Method, path: &str) -> bool {
    let path = path.trim_end_matches('/');
    match (method.as_str(), path) {
        ("POST", "/api/library/scan") => true,
        ("POST", "/api/library/organize/preview") => true,
        ("POST", "/api/library/organize/apply") => true,
        ("POST", "/api/system/shutdown") => true,
        ("POST", "/api/shares") => true,
        ("GET", "/api/shares") => true,
        ("DELETE", p) if p.starts_with("/api/shares/") => true,
        // 创建歌单
        ("POST", "/api/playlists") => true,
        ("POST", "/api/playlists/sync") => true,
        // 删除歌单
        ("DELETE", p) if p.starts_with("/api/playlists/") => true,
        // 改名 / 加减曲（load/play 留给 listener）
        ("POST", p)
            if p.starts_with("/api/playlists/")
                && (p.ends_with("/rename") || p.ends_with("/add") || p.ends_with("/remove")) =>
        {
            true
        }
        _ => false,
    }
}

/// 分享 scope 路径约束（在 listener 能力之上再收紧）。
///
/// - `library`：与 listener 相同读路径
/// - `playlist`：仅允许该歌单读、播放控制、以及 stream（成员校验在 handler）
///
/// # 参数
/// - `share`：分享主体
/// - `method`：HTTP 方法
/// - `path`：路径
///
/// # 返回值
/// - `Result<(), ApiError>`：越权 403
pub fn enforce_share_scope(
    share: &SharePrincipal,
    method: &Method,
    path: &str,
) -> Result<(), ApiError> {
    let path = path.trim_end_matches('/');
    let method = method.as_str();

    // 分享主体禁止管理类（requires_admin 已拦）；再禁分享自举
    if path.starts_with("/api/shares") {
        return Err(ApiError::forbidden());
    }

    if share.scope_kind != "playlist" {
        return Ok(());
    }

    let Some(name) = share
        .scope_ref
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Err(ApiError::forbidden());
    };

    // 允许的 playlist 范围路径
    let playlist_prefix = format!("/api/playlists/{name}");
    let allowed = match method {
        "GET"
            if path == "/api/system/me"
            || path == "/api/system/status"
            || path == "/api/system/config"
            || path == "/api/bootstrap"
            || path == "/api/player/status"
            || path == "/api/tasks/current"
            || path == "/api/playlists"
            || path == playlist_prefix
            || path.starts_with("/api/library/songs/") // stream/show；成员校验 handler
            || path == "/api/tracks/content" =>
        {
            true
        }
        "POST"
            if path.starts_with("/api/player/")
                || path.starts_with("/api/queue/")
                || path == "/api/playlists/play"
                || path == format!("{playlist_prefix}/load")
                || path == "/api/open" =>
        {
            true
        }
        _ => false,
    };

    if allowed {
        Ok(())
    } else {
        Err(ApiError::forbidden())
    }
}

#[cfg(test)]
mod tests;
