use axum::http::Method;

use crate::daemon::auth::AuthRole;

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

/// 判断该 HTTP 方法 + 路径是否要求 admin（listener 将收到 403）。
///
/// 表驱动集中点：读库/stream/播放控制对 listener 放行；扫库、整理、歌单写、关机等仅 admin。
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

#[cfg(test)]
mod tests;
