use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderName, HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};

use crate::core::config::settings::Settings;
use crate::daemon::app::AppState;

#[cfg(test)]
mod tests;

/// 响应头：标识当前 Web UI 静态资源来自编译期内嵌（`embedded`）还是外部目录（`external`）。
const HEADER_WEB_SOURCE: HeaderName = HeaderName::from_static("x-melo-web-source");

/// 自动探测的默认外置前端热更目录名（位于 `<data_dir>/web-dist`）。
const DEFAULT_EXTERNAL_WEB_DIR_NAME: &str = "web-dist";

/// 静态资源来源标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WebAssetSource {
    /// 编译期内嵌产物（`melo-web-assets`）。
    Embedded,
    /// 外置静态目录（`daemon.web_dist_dir` 或 `<data_dir>/web-dist`）。
    External,
}

impl WebAssetSource {
    /// 返回用于 HTTP 响应头的稳定来源文本。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `&'static str`：`embedded` 或 `external`
    fn as_header_str(self) -> &'static str {
        match self {
            Self::Embedded => "embedded",
            Self::External => "external",
        }
    }
}

/// 读取文件修改时间的 Unix 毫秒时间戳。
///
/// # 参数
/// - `path`：目标文件路径
///
/// # 返回值
/// - `Option<u64>`：文件存在且可读取修改时间时返回毫秒时间戳，否则返回 `None`
fn file_mtime_epoch_ms(path: &Path) -> Option<u64> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    let duration = modified.duration_since(UNIX_EPOCH).ok()?;
    u64::try_from(duration.as_millis()).ok()
}

/// 根据构建时间戳在「外部静态目录」与「编译期内嵌资源」之间自动择新。
///
/// 判定规则：
/// - 外部目录含 `index.html` 且内嵌包也有有效 `index.html` 时：
///   - 显式 `daemon.web_dist_dir`：外部 `index.html` mtime >= 内嵌时间戳则走外部，否则走更新的内嵌版本；
///   - 默认探测 `<data_dir>/web-dist`：仅当外部 `index.html` mtime 严格大于内嵌时间戳时走外部，
///     从而确保升级单二进制后永不被旧版热更目录遮蔽。
/// - 内嵌包为空（裸构建未先编前端）时：只要外部目录可用即走外部；
/// - 显式 `daemon.web_dist_dir` 存在但未包含 `index.html`（如局部资产覆盖或测试夹具）时，保持兼容走外部。
///
/// # 参数
/// - `external_dir`：候选外部目录路径
/// - `is_explicit_external`：是否来自显式配置的 `daemon.web_dist_dir`
/// - `embedded_has_index`：内嵌包是否包含 `index.html`
/// - `embedded_built_at_ms`：内嵌前端产物的构建毫秒时间戳
///
/// # 返回值
/// - `Option<PathBuf>`：选中外部目录时返回 `Some(path)`，选中内嵌资源时返回 `None`
fn select_external_web_dir(
    external_dir: Option<&Path>,
    is_explicit_external: bool,
    embedded_has_index: bool,
    embedded_built_at_ms: u64,
) -> Option<PathBuf> {
    let dir = external_dir.filter(|path| path.is_dir())?;
    let external_index_ms = file_mtime_epoch_ms(&dir.join("index.html"));
    let embedded_ready = embedded_has_index && embedded_built_at_ms > 0;

    match (external_index_ms, embedded_ready) {
        (Some(ext_ms), true) => {
            let prefer_external = if is_explicit_external {
                ext_ms >= embedded_built_at_ms
            } else {
                ext_ms > embedded_built_at_ms
            };
            prefer_external.then(|| dir.to_path_buf())
        }
        (Some(_), false) => Some(dir.to_path_buf()),
        (None, _) => is_explicit_external.then(|| dir.to_path_buf()),
    }
}

/// 解析当前请求应使用的外部 Web UI 目录（若内嵌资源更新或无可用外部目录则返回 `None`）。
///
/// # 参数
/// - `settings`：当前运行配置
///
/// # 返回值
/// - `Option<PathBuf>`：应走外部目录时返回目录路径，否则走编译期内嵌资源
fn resolve_active_web_root(settings: &Settings) -> Option<PathBuf> {
    let (candidate, is_explicit) = match settings.daemon.web_dist_dir.as_ref() {
        Some(path) => (path.as_std_path().to_path_buf(), true),
        None => (
            settings
                .config_base_dir()
                .join(DEFAULT_EXTERNAL_WEB_DIR_NAME),
            false,
        ),
    };
    select_external_web_dir(
        Some(&candidate),
        is_explicit,
        melo_web_assets::has_index(),
        melo_web_assets::built_at_epoch_ms(),
    )
}

/// 处理非 `/api/*` 路径的静态资源与 React SPA 回退托管。
///
/// 查找优先级（按时间戳自动择新）：
/// 1. 读取显式 `daemon.web_dist_dir` 或默认 `<data_dir>/web-dist`，与编译期内嵌资源比对 `index.html` 构建时间，择新提供服务；
/// 2. 外部目录读取带严格路径穿越校验，且支持无重启秒级热替换；
/// 3. 对无扩展名的前端路由回退到 `index.html`；`/api`、`/api/*`、`/mcp` 与 `/mcp/*` 绝不回退，始终返回 404。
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
    if let Some(root) = resolve_active_web_root(&state.settings) {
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

/// 构造静态资源响应（支持 `HEAD` 跳过响应体，并附带资源来源响应头）。
fn build_asset_response(
    rel_path: &str,
    bytes: Vec<u8>,
    is_head: bool,
    source: WebAssetSource,
) -> Response {
    let mime = mime_guess::from_path(rel_path)
        .first_raw()
        .unwrap_or("application/octet-stream");
    let content_type = HeaderValue::from_str(mime)
        .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
    let cache_control = HeaderValue::from_static(cache_control_for_asset(rel_path));
    let content_len = HeaderValue::from_str(&bytes.len().to_string())
        .unwrap_or_else(|_| HeaderValue::from_static("0"));
    let web_source = HeaderValue::from_static(source.as_header_str());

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
            (HEADER_WEB_SOURCE, web_source),
        ],
        body,
    )
        .into_response()
}

/// 从外部静态目录提供文件及 SPA 回退。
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
        return build_asset_response(
            &target_rel.to_string_lossy(),
            bytes,
            is_head,
            WebAssetSource::External,
        );
    }

    // 仅对无扩展名的前端路由做 SPA index.html 回退；缺失的静态资产直接 404。
    if target_rel.extension().is_none() {
        let index = root.join("index.html");
        if let Ok(index) = index.canonicalize()
            && index.starts_with(&root)
            && index.is_file()
            && let Ok(bytes) = std::fs::read(&index)
        {
            return build_asset_response("index.html", bytes, is_head, WebAssetSource::External);
        }
    }

    StatusCode::NOT_FOUND.into_response()
}

/// 从编译期 `melo-web-assets` 内嵌资源提供静态文件及 SPA 回退。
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

    if let Some(bytes) = melo_web_assets::get(&target) {
        return build_asset_response(
            &target,
            bytes.into_owned(),
            is_head,
            WebAssetSource::Embedded,
        );
    }

    if Path::new(&target).extension().is_none()
        && let Some(index) = melo_web_assets::get("index.html")
    {
        return build_asset_response(
            "index.html",
            index.into_owned(),
            is_head,
            WebAssetSource::Embedded,
        );
    }

    StatusCode::NOT_FOUND.into_response()
}
