use std::path::{Component, Path, PathBuf};

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use rust_embed::RustEmbed;

use crate::daemon::app::AppState;

#[cfg(test)]
mod tests;

/// 编译期默认内嵌的 Web UI 静态资源（由 `build.rs` 绑定至 `apps/web/dist` 或空目录回退）。
#[derive(RustEmbed)]
#[folder = "$MELO_EMBED_WEB_DIR"]
struct EmbeddedWebAssets;

/// 处理非 `/api/*` 路径的静态资源与 React SPA 回退托管。
///
/// 查找优先级：
/// 1. 若配置了 `daemon.web_dist_dir` 且目录存在，优先从外部目录读取（带路径穿越校验）；
/// 2. 否则从单二进制内嵌的 `EmbeddedWebAssets` 读取；
/// 3. 对无扩展名的前端路由回退到 `index.html`；`/api` 与 `/api/*` 绝不回退，始终返回 404。
///
/// # 参数
/// - `state`：应用状态
/// - `method`：HTTP 方法（仅允许 `GET` / `HEAD`）
/// - `uri`：请求 URI
///
/// # 返回值
/// - `Response`：静态文件内容、`index.html` 回退页或 404
pub async fn serve_web_ui(State(state): State<AppState>, method: Method, uri: Uri) -> Response {
    let path = uri.path();
    if path == "/api" || path.starts_with("/api/") || path == "/mcp" || path.starts_with("/mcp/") {
        return StatusCode::NOT_FOUND.into_response();
    }
    if method != Method::GET && method != Method::HEAD {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }

    let is_head = method == Method::HEAD;
    let rel_path = path.trim_start_matches('/');
    let external_root = state
        .settings
        .daemon
        .web_dist_dir
        .as_ref()
        .map(|p| p.as_std_path().to_path_buf())
        .filter(|p| p.is_dir());

    if let Some(root) = external_root {
        return serve_from_disk(&root, rel_path, is_head);
    }

    serve_from_embedded(rel_path, is_head)
}

/// 判断请求相对路径是否包含非法组件（禁止 `..` 或绝对前缀）。
fn sanitize_relative_path(raw: &str) -> Option<PathBuf> {
    let mut clean = PathBuf::new();
    for component in Path::new(raw).components() {
        match component {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(clean)
}

/// 根据文件路径生成合理的 `Cache-Control` 策略（Vite hashed `/assets/*` 长缓存，入口文件不缓存）。
fn cache_control_for_asset(rel_path: &str) -> &'static str {
    if rel_path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else if rel_path.ends_with(".html") || rel_path.ends_with(".webmanifest") {
        "no-cache"
    } else {
        "public, max-age=3600"
    }
}

/// 构造静态资源响应（支持 `HEAD` 跳过响应体）。
fn build_asset_response(rel_path: &str, bytes: Vec<u8>, is_head: bool) -> Response {
    let mime = mime_guess::from_path(rel_path)
        .first_raw()
        .unwrap_or("application/octet-stream");
    let content_type = HeaderValue::from_str(mime)
        .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
    let cache_control = HeaderValue::from_static(cache_control_for_asset(rel_path));
    let content_len = HeaderValue::from_str(&bytes.len().to_string())
        .unwrap_or_else(|_| HeaderValue::from_static("0"));

    let body = if is_head {
        Body::empty()
    } else {
        Body::from(bytes)
    };
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, cache_control),
            (header::CONTENT_LENGTH, content_len),
        ],
        body,
    )
        .into_response()
}

/// 从外部 `daemon.web_dist_dir` 目录提供静态文件及 SPA 回退。
fn serve_from_disk(root: &Path, rel_path: &str, is_head: bool) -> Response {
    let Some(clean_rel) = sanitize_relative_path(rel_path) else {
        return StatusCode::BAD_REQUEST.into_response();
    };

    let target_rel = if clean_rel.as_os_str().is_empty() {
        PathBuf::from("index.html")
    } else {
        clean_rel
    };

    let Ok(root) = root.canonicalize() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let candidate = root.join(&target_rel);
    if let Ok(candidate) = candidate.canonicalize()
        && candidate.starts_with(&root)
        && candidate.is_file()
        && let Ok(bytes) = std::fs::read(&candidate)
    {
        return build_asset_response(&target_rel.to_string_lossy(), bytes, is_head);
    }

    // 仅对无扩展名的前端路由做 SPA index.html 回退；缺失的静态资产直接 404。
    if target_rel.extension().is_none() {
        let index = root.join("index.html");
        if let Ok(index) = index.canonicalize()
            && index.starts_with(&root)
            && index.is_file()
            && let Ok(bytes) = std::fs::read(&index)
        {
            return build_asset_response("index.html", bytes, is_head);
        }
    }

    StatusCode::NOT_FOUND.into_response()
}

/// 从编译期 `rust-embed` 资源提供静态文件及 SPA 回退。
fn serve_from_embedded(rel_path: &str, is_head: bool) -> Response {
    let Some(clean_rel) = sanitize_relative_path(rel_path) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let normalized = clean_rel.to_string_lossy().replace('\\', "/");
    let target = if normalized.is_empty() {
        "index.html".to_string()
    } else {
        normalized
    };

    if let Some(asset) = EmbeddedWebAssets::get(&target) {
        return build_asset_response(&target, asset.data.into_owned(), is_head);
    }

    if Path::new(&target).extension().is_none()
        && let Some(index) = EmbeddedWebAssets::get("index.html")
    {
        return build_asset_response("index.html", index.data.into_owned(), is_head);
    }

    StatusCode::NOT_FOUND.into_response()
}
