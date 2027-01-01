use std::net::IpAddr;

use axum::Router;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderName, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use tokio_util::sync::CancellationToken;
use tower_http::compression::CompressionLayer;
use tower_http::compression::predicate::Predicate;
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::trace::TraceLayer;
use utoipa::OpenApi;
use utoipa_swagger_ui::SwaggerUi;

use crate::api::error::ApiError;
use crate::core::config::settings::DaemonSettings;
use crate::daemon::app::AppState;
use crate::daemon::auth::{MEDIA_TICKET_HEADER, auth_middleware, is_authorized};

/// CORS 解析模式（启动日志与 allowlist 状态机共用）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CorsMode {
    /// `daemon.cors_origins` 非空：精确匹配 allowlist。
    Allowlist,
    /// 空列表 + loopback host：本地 Vite/Tauri 开发谓词。
    DevPredicate,
    /// 空列表 + 非 loopback host：拒绝跨域。
    DenyCrossOrigin,
}

impl CorsMode {
    /// 返回稳定的日志标签。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `&'static str`：`allowlist` / `dev_predicate` / `deny_cross_origin`
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Allowlist => "allowlist",
            Self::DevPredicate => "dev_predicate",
            Self::DenyCrossOrigin => "deny_cross_origin",
        }
    }
}

/// 根据 daemon 配置解析 CORS 模式。
///
/// # 参数
/// - `daemon`：daemon 配置
///
/// # 返回值
/// - `CorsMode`：当前应使用的 CORS 策略
pub fn resolve_cors_mode(daemon: &DaemonSettings) -> CorsMode {
    if !daemon.cors_origins.is_empty() {
        return CorsMode::Allowlist;
    }
    if is_loopback_host(&daemon.host) {
        CorsMode::DevPredicate
    } else {
        CorsMode::DenyCrossOrigin
    }
}

/// 判断配置 host 是否视为 loopback（含 `localhost`）。
///
/// # 参数
/// - `host`：`daemon.host` 文本
///
/// # 返回值
/// - `bool`：loopback 时为 true
pub fn is_loopback_host(host: &str) -> bool {
    let host = host.trim();
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    host.parse::<IpAddr>()
        .map(|ip| ip.is_loopback())
        .unwrap_or(false)
}

/// 判断 Origin 是否为官方 Tauri 桌面壳固定来源。
///
/// 普通 Web 浏览器禁止网页伪造上述协议/保留主机 Origin；放行这些来源可让
/// macOS/Windows/Linux 桌面端直连自托管远端服务端，而业务路由仍受 Bearer Token 鉴权保护。
///
/// # 参数
/// - `origin`：请求 `Origin` 头值
///
/// # 返回值
/// - `bool`：严格匹配 Tauri 桌面端固定来源时返回 true
pub fn is_tauri_desktop_origin(origin: &str) -> bool {
    matches!(
        origin,
        "tauri://localhost"
            | "asset://localhost"
            | "http://tauri.localhost"
            | "https://tauri.localhost"
    )
}

/// 判断 Origin 在给定模式下是否允许。
///
/// # 参数
/// - `mode`：CORS 模式
/// - `allowlist`：配置的 origin 列表
/// - `origin`：请求 Origin
///
/// # 返回值
/// - `bool`：允许时为 true
pub fn is_cors_origin_allowed(mode: CorsMode, allowlist: &[String], origin: &str) -> bool {
    if matches!(origin, "null" | "*" | "") {
        return false;
    }
    if is_tauri_desktop_origin(origin) {
        return true;
    }
    match mode {
        CorsMode::Allowlist => allowlist.iter().any(|item| item == origin),
        CorsMode::DevPredicate => is_dev_cors_origin(origin),
        CorsMode::DenyCrossOrigin => false,
    }
}

/// 本地开发 Origin 谓词（仅项目的 Vite / Tauri 来源）。
///
/// # 参数
/// - `origin`：请求 Origin
///
/// # 返回值
/// - `bool`：匹配开发白名单时为 true
pub fn is_dev_cors_origin(origin: &str) -> bool {
    if is_tauri_desktop_origin(origin) {
        return true;
    }
    let Ok(url) = reqwest::Url::parse(origin) else {
        return false;
    };
    matches!(url.scheme(), "http" | "https")
        && url.origin().ascii_serialization() == origin
        && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
        && matches!(url.port(), Some(5173 | 4173))
}

/// CORS 只控制浏览器是否可以读取响应，不能阻止跨站写入或 WS 升级。
/// daemon 只直接提供 HTTP；HTTPS 反向代理需透传 Host 与 X-Forwarded-Proto。
async fn origin_guard(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let headers = request.headers();
    let daemon = &state.settings.daemon;
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .or_else(|| request.uri().authority().map(|value| value.as_str()));
    // 在免登录模式下，不把浏览器可任意选择的 DNS 名当成本机同源。
    if !state.settings.auth.enabled
        && let Some(host) = host
        && !host
            .parse::<axum::http::uri::Authority>()
            .is_ok_and(|v| is_loopback_host(v.host().trim_matches(['[', ']'])))
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    if let Some(origin) = headers.get(header::ORIGIN) {
        let Ok(origin) = origin.to_str() else {
            return StatusCode::FORBIDDEN.into_response();
        };
        let scheme = if crate::api::auth::is_https_request(headers) {
            "https"
        } else {
            "http"
        };
        let same_origin = host.is_some_and(|host| origin == format!("{scheme}://{host}"));
        if headers.get_all(header::ORIGIN).iter().count() != 1
            || (!same_origin
                && !is_cors_origin_allowed(resolve_cors_mode(daemon), &daemon.cors_origins, origin))
        {
            return StatusCode::FORBIDDEN.into_response();
        }
    } else if headers
        .get("sec-fetch-site")
        .is_some_and(|v| v == "cross-site")
        && !matches!(*request.method(), Method::GET | Method::HEAD)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    next.run(request).await
}

/// 构建 daemon 路由。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Router`：Axum 路由
pub fn router(state: AppState) -> Router {
    // health 与 auth 会话入口保持匿名，便于反代探活和浏览器解锁登录。
    let public = Router::new()
        .route(
            "/api/health",
            axum::routing::get(crate::api::system::health),
        )
        .route(
            "/api/system/health",
            axum::routing::get(crate::api::system::health),
        )
        .route(
            "/api/auth/status",
            axum::routing::get(crate::api::auth::status),
        )
        .route(
            "/api/auth/session",
            axum::routing::post(crate::api::auth::create_session)
                .delete(crate::api::auth::delete_session),
        );

    // HTTP 业务路由走 Bearer 中间件；WS 在 handler 内按统一三通道鉴权。
    let protected_api = Router::new()
        .route(
            "/api/bootstrap",
            axum::routing::get(crate::api::bootstrap::show),
        )
        .route(
            "/api/tasks/current",
            axum::routing::get(crate::api::tasks::current),
        )
        .route(
            "/api/system/status",
            axum::routing::get(crate::api::system::status),
        )
        .route(
            "/api/system/shutdown",
            axum::routing::post(crate::api::system::shutdown),
        )
        .route(
            "/api/system/config",
            axum::routing::get(crate::api::system::config),
        )
        .route(
            "/api/system/runtime-config",
            axum::routing::get(crate::api::system::get_runtime_config)
                .put(crate::api::system::update_runtime_config),
        )
        .route("/api/system/me", axum::routing::get(crate::api::system::me))
        .route(
            "/api/system/fs/browse",
            axum::routing::get(crate::api::system::browse_fs),
        )
        .route(
            "/api/player/status",
            axum::routing::get(crate::api::player::status),
        )
        .route(
            "/api/player/play",
            axum::routing::post(crate::api::player::play),
        )
        .route(
            "/api/player/pause",
            axum::routing::post(crate::api::player::pause),
        )
        .route(
            "/api/player/toggle",
            axum::routing::post(crate::api::player::toggle),
        )
        .route(
            "/api/player/stop",
            axum::routing::post(crate::api::player::stop),
        )
        .route(
            "/api/player/next",
            axum::routing::post(crate::api::player::next),
        )
        .route(
            "/api/player/prev",
            axum::routing::post(crate::api::player::prev),
        )
        .route(
            "/api/player/skip-next",
            axum::routing::post(crate::api::player::skip_next),
        )
        .route(
            "/api/player/skip-prev",
            axum::routing::post(crate::api::player::skip_prev),
        )
        .route(
            "/api/player/volume",
            axum::routing::post(crate::api::player::set_volume),
        )
        .route(
            "/api/player/mute",
            axum::routing::post(crate::api::player::mute),
        )
        .route(
            "/api/player/unmute",
            axum::routing::post(crate::api::player::unmute),
        )
        .route(
            "/api/player/mode",
            axum::routing::post(crate::api::player::set_mode),
        )
        .route(
            "/api/player/seek",
            axum::routing::post(crate::api::player::seek),
        )
        .route(
            "/api/player/output/status",
            axum::routing::get(crate::api::player_output::output_status),
        )
        .route(
            "/api/player/output/acquire",
            axum::routing::post(crate::api::player_output::output_acquire),
        )
        .route(
            "/api/player/output/release",
            axum::routing::post(crate::api::player_output::output_release),
        )
        .route(
            "/api/player/output/heartbeat",
            axum::routing::post(crate::api::player_output::output_heartbeat),
        )
        .route(
            "/api/player/output/steal",
            axum::routing::post(crate::api::player_output::output_steal),
        )
        .route(
            "/api/queue/add",
            axum::routing::post(crate::api::queue::add),
        )
        .route(
            "/api/queue/insert",
            axum::routing::post(crate::api::queue::insert),
        )
        .route(
            "/api/queue/clear",
            axum::routing::post(crate::api::queue::clear),
        )
        .route(
            "/api/queue/play",
            axum::routing::post(crate::api::queue::play_index),
        )
        .route(
            "/api/queue/select",
            axum::routing::post(crate::api::queue::select_index),
        )
        .route(
            "/api/queue/remove",
            axum::routing::post(crate::api::queue::remove),
        )
        .route(
            "/api/queue/move",
            axum::routing::post(crate::api::queue::move_item),
        )
        .route("/api/open", axum::routing::post(crate::api::open::open))
        .route("/api/tui/home", axum::routing::get(crate::api::tui::home))
        .route(
            "/api/playlists",
            axum::routing::get(crate::api::playlist::list).post(crate::api::playlist::create),
        )
        .route(
            "/api/playlists/smart",
            axum::routing::post(crate::api::playlist::upsert_smart),
        )
        .route(
            "/api/playlists/preview",
            axum::routing::get(crate::api::playlist::preview),
        )
        .route(
            "/api/playlists/play",
            axum::routing::post(crate::api::playlist::play),
        )
        .route(
            "/api/playlists/play-command",
            axum::routing::post(crate::api::playlist::play_command),
        )
        .route(
            "/api/playlists/sync",
            axum::routing::post(crate::api::playlist::sync),
        )
        .route(
            "/api/playlists/folder",
            axum::routing::post(crate::api::playlist_io::pin_folder),
        )
        .route(
            "/api/playlists/folder/batch",
            axum::routing::post(crate::api::playlist_io::batch_pin_folders),
        )
        .route(
            "/api/playlists/import",
            axum::routing::post(crate::api::playlist_io::commit_import),
        )
        .route(
            "/api/playlists/import/preview",
            axum::routing::post(crate::api::playlist_io::preview_import),
        )
        .route(
            "/api/playlists/import/server-files",
            axum::routing::get(crate::api::playlist_io::browse_server_playlists),
        )
        .route(
            "/api/playlists/import/server-dir",
            axum::routing::post(crate::api::playlist_io::batch_import_server_dir),
        )
        .route(
            "/api/playlists/{name}",
            axum::routing::get(crate::api::playlist::show).delete(crate::api::playlist::delete),
        )
        .route(
            "/api/playlists/{name}/cover",
            axum::routing::get(crate::api::playlist::get_cover)
                .head(crate::api::playlist::get_cover)
                .put(crate::api::playlist::put_cover)
                .delete(crate::api::playlist::delete_cover)
                .layer(axum::extract::DefaultBodyLimit::max(16 * 1024 * 1024)),
        )
        .route(
            "/api/playlists/{name}/folder",
            axum::routing::patch(crate::api::playlist_io::update_folder),
        )
        .route(
            "/api/playlists/{name}/snapshot",
            axum::routing::post(crate::api::playlist_io::snapshot),
        )
        .route(
            "/api/playlists/{name}/export",
            axum::routing::get(crate::api::playlist_io::export_playlist),
        )
        .route(
            "/api/playlists/{name}/rename",
            axum::routing::post(crate::api::playlist::rename),
        )
        .route(
            "/api/playlists/{name}/add",
            axum::routing::post(crate::api::playlist::add_songs),
        )
        .route(
            "/api/playlists/{name}/remove",
            axum::routing::post(crate::api::playlist::remove_songs),
        )
        .route(
            "/api/playlists/{name}/load",
            axum::routing::post(crate::api::playlist::load),
        )
        .route(
            "/api/library/scan",
            axum::routing::post(crate::api::library::scan),
        )
        .route(
            "/api/library/upload",
            axum::routing::post(crate::api::library::upload_audio).layer(
                axum::extract::DefaultBodyLimit::max(crate::api::library::MAX_LIBRARY_UPLOAD_BYTES),
            ),
        )
        .route(
            "/api/library/scan/start",
            axum::routing::post(crate::api::library::start_scan_job),
        )
        .route(
            "/api/library/scan/status",
            axum::routing::get(crate::api::library::scan_status),
        )
        .route(
            "/api/library/scan/cancel",
            axum::routing::post(crate::api::library::cancel_scan),
        )
        .route(
            "/api/library/fingerprints/status",
            axum::routing::get(crate::api::library::fingerprint_status),
        )
        .route(
            "/api/library/fingerprints/compute",
            axum::routing::post(crate::api::library::start_fingerprint_compute),
        )
        .route(
            "/api/library/fingerprints/cancel",
            axum::routing::post(crate::api::library::cancel_fingerprint_compute),
        )
        .route(
            "/api/library/recognize/status",
            axum::routing::get(crate::api::library::recognize_status),
        )
        .route(
            "/api/library/recognize/index",
            axum::routing::post(crate::api::library::start_landmark_index),
        )
        .route(
            "/api/library/recognize/index/cancel",
            axum::routing::post(crate::api::library::cancel_landmark_index),
        )
        .route(
            "/api/library/recognize/audio",
            axum::routing::post(crate::api::library::recognize_audio_upload).layer(
                axum::extract::DefaultBodyLimit::max(
                    crate::api::library::MAX_RECOGNIZE_AUDIO_BYTES,
                ),
            ),
        )
        .route(
            "/api/library/recognize/devices",
            axum::routing::get(crate::api::library::list_recognize_devices),
        )
        .route(
            "/api/library/recognize/live/start",
            axum::routing::post(crate::api::library::start_live_recognize),
        )
        .route(
            "/api/library/recognize/live/status",
            axum::routing::get(crate::api::library::live_recognize_status),
        )
        .route(
            "/api/library/recognize/live/stop",
            axum::routing::post(crate::api::library::stop_live_recognize),
        )
        .route(
            "/api/library/duplicates",
            axum::routing::get(crate::api::library::list_library_duplicates),
        )
        .route(
            "/api/library/duplicates/dismiss",
            axum::routing::post(crate::api::library::dismiss_duplicates),
        )
        .route(
            "/api/library/duplicates/undismiss",
            axum::routing::post(crate::api::library::undismiss_duplicates),
        )
        .route(
            "/api/library/duplicates/resolve",
            axum::routing::post(crate::api::library::resolve_duplicates),
        )
        .route(
            "/api/library/organize/presets",
            axum::routing::get(crate::api::library::organize_presets),
        )
        .route(
            "/api/library/organize/preview",
            axum::routing::post(crate::api::library::preview_organize),
        )
        .route(
            "/api/library/organize/apply",
            axum::routing::post(crate::api::library::apply_organize),
        )
        .route(
            "/api/library/tags",
            axum::routing::get(crate::api::library::list_library_tags)
                .post(crate::api::library::create_library_tag),
        )
        .route(
            "/api/library/tags/merge",
            axum::routing::post(crate::api::library::merge_library_tags),
        )
        .route(
            "/api/library/tags/batch-assign",
            axum::routing::post(crate::api::library::batch_assign_library_tags),
        )
        .route(
            "/api/library/tags/{id}",
            axum::routing::patch(crate::api::library::update_library_tag)
                .delete(crate::api::library::delete_library_tag),
        )
        .route(
            "/api/library/songs/{id}/custom-tags",
            axum::routing::get(crate::api::library::get_song_custom_tags_api)
                .put(crate::api::library::set_song_custom_tags_api),
        )
        .route(
            "/api/library/songs/{id}/custom-fields",
            axum::routing::get(crate::api::library::get_song_custom_fields_api)
                .put(crate::api::library::set_song_custom_fields_api),
        )
        .route(
            "/api/library/songs/{id}/embed-all",
            axum::routing::post(crate::api::library::embed_song_all_api),
        )
        .route(
            "/api/library/custom-fields/keys",
            axum::routing::get(crate::api::library::list_library_custom_field_keys),
        )
        .route(
            "/api/library/query",
            axum::routing::get(crate::api::library::query_library_enriched),
        )
        .route(
            "/api/library/modify",
            axum::routing::post(crate::api::library::modify_library_songs_api),
        )
        .route(
            "/api/library/roots",
            axum::routing::get(crate::api::library::list_roots)
                .post(crate::api::library::create_root),
        )
        .route(
            "/api/library/roots/{id}",
            axum::routing::patch(crate::api::library::update_root)
                .delete(crate::api::library::delete_root),
        )
        .route(
            "/api/library/folders",
            axum::routing::get(crate::api::library::browse_folders),
        )
        .route(
            "/api/library/songs",
            axum::routing::get(crate::api::library::list_songs),
        )
        .route(
            "/api/library/songs/{id}",
            axum::routing::get(crate::api::library::show_song),
        )
        .route(
            "/api/library/songs/{id}/lyrics",
            axum::routing::get(crate::api::library::song_lyrics),
        )
        .route(
            "/api/library/songs/{id}/artwork",
            axum::routing::get(crate::api::library::song_artwork),
        )
        .route(
            "/api/library/songs/{id}/stream",
            axum::routing::get(crate::api::library_stream::stream_song)
                .head(crate::api::library_stream::stream_song),
        )
        .route(
            "/api/library/songs/{id}/stream/prewarm",
            axum::routing::post(crate::api::library_stream::prewarm_song_stream),
        )
        .route(
            "/api/library/songs/{id}/tags",
            axum::routing::patch(crate::api::library::update_song_tags),
        )
        .route(
            "/api/library/songs/{id}/assets",
            axum::routing::post(crate::api::library::save_song_assets_api)
                .layer(axum::extract::DefaultBodyLimit::max(16 * 1024 * 1024)),
        )
        .route(
            "/api/library/sidecars/scan",
            axum::routing::get(crate::api::library::scan_sidecars),
        )
        .route(
            "/api/library/sidecars/pack",
            axum::routing::post(crate::api::library::pack_sidecars),
        )
        .route(
            "/api/library/covers/stats",
            axum::routing::get(crate::api::library::library_covers_stats),
        )
        .route(
            "/api/library/covers/compress",
            axum::routing::post(crate::api::library::library_compress_covers),
        )
        .route(
            "/api/library/edit-policy",
            axum::routing::get(crate::api::library::get_edit_policy)
                .put(crate::api::library::update_edit_policy),
        )
        .route(
            "/api/library/songs/{id}/preference",
            axum::routing::patch(crate::api::library::update_song_preference),
        )
        .route(
            "/api/user/view-preferences",
            axum::routing::get(crate::api::library::list_view_preferences),
        )
        .route(
            "/api/user/view-preferences/{view_key}",
            axum::routing::put(crate::api::library::upsert_view_preference),
        )
        .route(
            "/api/user/preferences/{namespace}",
            axum::routing::get(crate::api::fonts::get_user_preference)
                .put(crate::api::fonts::upsert_user_preference),
        )
        .route(
            "/api/fonts",
            axum::routing::get(crate::api::fonts::list_fonts).post(
                axum::routing::post(crate::api::fonts::upload_font).layer(
                    axum::extract::DefaultBodyLimit::max(
                        crate::domain::fonts::MAX_CUSTOM_FONT_BYTES,
                    ),
                ),
            ),
        )
        .route(
            "/api/fonts/{id}",
            axum::routing::delete(crate::api::fonts::delete_font),
        )
        .route(
            "/api/fonts/{id}/file",
            axum::routing::get(crate::api::fonts::serve_font_file),
        )
        .route(
            "/api/fonts/catalog/{key}/install",
            axum::routing::post(crate::api::fonts::install_catalog_font),
        )
        .route(
            "/api/stats/play-events",
            axum::routing::post(crate::api::stats::record_play_event),
        )
        .route(
            "/api/stats/play-events/batch",
            axum::routing::post(crate::api::stats::record_play_events_batch),
        )
        .route(
            "/api/stats/overview",
            axum::routing::get(crate::api::stats::overview),
        )
        .route(
            "/api/stats/songs/{id}",
            axum::routing::get(crate::api::stats::song_stats),
        )
        .route(
            "/api/stats/context",
            axum::routing::post(crate::api::stats::context_stats),
        )
        .route(
            "/api/storage/overview",
            axum::routing::get(crate::api::storage::overview),
        )
        .route(
            "/api/storage/blobs/gc",
            axum::routing::post(crate::api::storage::gc_orphan_blobs),
        )
        .route(
            "/api/storage/overlays",
            axum::routing::get(crate::api::storage::list_overlays),
        )
        .route(
            "/api/storage/overlays/writeback",
            axum::routing::post(crate::api::storage::writeback_overlays),
        )
        .route(
            "/api/devices",
            axum::routing::get(crate::api::stats::list_devices),
        )
        .route(
            "/api/devices/{device_id}",
            axum::routing::put(crate::api::stats::upsert_device)
                .delete(crate::api::stats::delete_device),
        )
        .route(
            "/api/audio/devices",
            axum::routing::get(crate::api::audio::list_devices),
        )
        .route(
            "/api/audio/status",
            axum::routing::get(crate::api::audio::status),
        )
        .route(
            "/api/audio/config",
            axum::routing::post(crate::api::audio::update_config),
        )
        .route(
            "/api/audio/meter",
            axum::routing::get(crate::api::audio::meter),
        )
        .route(
            "/api/plugins",
            axum::routing::get(crate::api::plugins::list_plugins),
        )
        .route(
            "/api/plugins/reload",
            axum::routing::post(crate::api::plugins::reload_plugins),
        )
        .route(
            "/api/plugins/install",
            axum::routing::post(crate::api::plugins::install_plugin_zip)
                .layer(axum::extract::DefaultBodyLimit::max(16 * 1024 * 1024)),
        )
        .route(
            "/api/plugins/{id}",
            axum::routing::delete(crate::api::plugins::uninstall_plugin),
        )
        .route(
            "/api/plugins/{id}/state",
            axum::routing::put(crate::api::plugins::update_plugin_state),
        )
        .route(
            "/api/plugins/scrape/search",
            axum::routing::post(crate::api::plugins::scrape_search),
        )
        .route(
            "/api/plugins/scrape/resolve",
            axum::routing::post(crate::api::plugins::scrape_resolve),
        )
        .route(
            "/api/plugins/scrape/apply",
            axum::routing::post(crate::api::plugins::scrape_apply)
                .layer(axum::extract::DefaultBodyLimit::max(16 * 1024 * 1024)),
        )
        .route(
            "/api/plugins/scrape/batch/candidates",
            axum::routing::post(crate::api::plugins::scrape_batch_candidates),
        )
        .route(
            "/api/plugins/scrape/batch/preview",
            axum::routing::post(crate::api::plugins::scrape_batch_preview),
        )
        .route(
            "/api/plugins/search",
            axum::routing::post(crate::api::plugins::search_tracks),
        )
        .route(
            "/api/plugins/lyrics",
            axum::routing::post(crate::api::plugins::search_lyrics),
        )
        .route(
            "/api/plugins/metadata",
            axum::routing::post(crate::api::plugins::scrape_metadata),
        )
        .route(
            "/api/plugins/playlist/import",
            axum::routing::post(crate::api::plugins::import_playlist),
        )
        .route(
            "/api/plugins/stream/cache",
            axum::routing::post(crate::api::plugins::cache_stream),
        )
        .route(
            "/api/plugins/import",
            axum::routing::post(crate::api::plugins::import_track_to_library),
        )
        .route(
            "/api/plugins/discover/top-lists",
            axum::routing::post(crate::api::plugin_discover::discover_top_lists),
        )
        .route(
            "/api/plugins/discover/top-lists/detail",
            axum::routing::post(crate::api::plugin_discover::discover_top_list_detail),
        )
        .route(
            "/api/plugins/discover/sheets/tags",
            axum::routing::post(crate::api::plugin_discover::discover_sheet_tags),
        )
        .route(
            "/api/plugins/discover/sheets",
            axum::routing::post(crate::api::plugin_discover::discover_sheets),
        )
        .route(
            "/api/plugins/discover/sheets/detail",
            axum::routing::post(crate::api::plugin_discover::discover_sheet_detail),
        )
        .route(
            "/api/plugins/{id}/image",
            axum::routing::get(crate::api::plugin_discover::proxy_plugin_image),
        )
        .route(
            "/api/scrape/batch-run",
            axum::routing::post(crate::api::scrape::create_batch_run),
        )
        .route(
            "/api/scrape/reviews",
            axum::routing::get(crate::api::scrape::list_reviews),
        )
        .route(
            "/api/scrape/songs/{id}/state",
            axum::routing::post(crate::api::scrape::update_song_state),
        )
        .route(
            "/api/system/tools",
            axum::routing::get(crate::api::system::get_system_tools),
        )
        .route(
            "/api/system/tools/yt-dlp/update",
            axum::routing::post(crate::api::system::update_managed_ytdlp),
        )
        .route(
            "/api/system/tools/yt-dlp/managed",
            axum::routing::delete(crate::api::system::delete_managed_ytdlp),
        )
        .route(
            "/api/system/tools/ffmpeg/update",
            axum::routing::post(crate::api::system::update_managed_ffmpeg),
        )
        .route(
            "/api/system/tools/ffmpeg/managed",
            axum::routing::delete(crate::api::system::delete_managed_ffmpeg),
        )
        .route(
            "/api/downloads/status",
            axum::routing::get(crate::api::download::downloader_status),
        )
        .route(
            "/api/downloads/probe",
            axum::routing::post(crate::api::download::probe_download),
        )
        .route(
            "/api/downloads/submit",
            axum::routing::post(crate::api::download::submit_download),
        )
        .route(
            "/api/downloads/tasks",
            axum::routing::get(crate::api::download::list_tasks),
        )
        .route(
            "/api/downloads/tasks/{id}/retry",
            axum::routing::post(crate::api::download::retry_task),
        )
        .route(
            "/api/library/songs/{id}/danmaku",
            axum::routing::get(crate::api::download::get_song_danmaku),
        )
        .route(
            "/api/library/songs/{id}/mv",
            axum::routing::get(crate::api::download::stream_song_mv)
                .head(crate::api::download::stream_song_mv),
        )
        .route(
            "/api/library/artists",
            axum::routing::get(crate::api::library::list_artists),
        )
        .route(
            "/api/library/artists/{id}",
            axum::routing::get(crate::api::library::show_artist),
        )
        .route(
            "/api/library/albums",
            axum::routing::get(crate::api::library::list_albums),
        )
        .route(
            "/api/library/albums/{id}",
            axum::routing::get(crate::api::library::show_album),
        )
        .route(
            "/api/library/search",
            axum::routing::get(crate::api::library::search),
        )
        .route(
            "/api/library/stats",
            axum::routing::get(crate::api::library::stats),
        )
        .route(
            "/api/library/recent",
            axum::routing::get(crate::api::library::list_recent),
        )
        .route(
            "/api/library/artwork/{owner_kind}/{owner_id}",
            axum::routing::get(crate::api::library::artwork),
        )
        .route("/api/sources", axum::routing::get(crate::api::source::list))
        .route(
            "/api/sources/tracks",
            axum::routing::get(crate::api::source::tracks),
        )
        .route(
            "/api/tracks/content",
            axum::routing::get(crate::api::track::content),
        )
        .route(
            "/api/tracks/refresh",
            axum::routing::get(crate::api::track::refresh),
        );

    // 供 daemon 内置 Streamable HTTP `/mcp` 在进程内直调的 API 路由（调用方已在 `/mcp` 入口完成外层鉴权）。
    let in_process_api = public
        .clone()
        .merge(protected_api.clone())
        .with_state(state.clone());

    let protected = protected_api.layer(middleware::from_fn_with_state(
        state.clone(),
        auth_middleware,
    ));

    let websocket = Router::new()
        .route(
            "/api/ws/player",
            axum::routing::get(crate::api::ws::player_updates),
        )
        .route(
            "/api/ws/playback/runtime",
            axum::routing::get(crate::api::ws::playback_runtime_updates),
        )
        .route(
            "/api/ws/tui",
            axum::routing::get(crate::api::ws::tui_updates),
        )
        .route(
            "/api/ws/library",
            axum::routing::get(crate::api::ws::library_updates),
        )
        .route(
            "/api/ws/playlists",
            axum::routing::get(crate::api::ws::playlist_updates),
        )
        .route(
            "/api/ws/audio/meter",
            axum::routing::get(crate::api::ws::audio_meter_updates),
        );

    let mut api_and_ws = public
        .merge(protected)
        .merge(websocket)
        .layer(middleware::map_response(normalize_rejection));

    if state.settings.mcp.http_enabled {
        let cancel_token = CancellationToken::new();
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            let mut shutdown_rx = state.subscribe_shutdown();
            let cancel_on_shutdown = cancel_token.clone();
            handle.spawn(async move {
                loop {
                    if *shutdown_rx.borrow() || shutdown_rx.changed().await.is_err() {
                        cancel_on_shutdown.cancel();
                        break;
                    }
                }
            });
        }
        let mcp_service = crate::mcp::build_streamable_http_service(in_process_api, cancel_token);
        let mcp_router = Router::new()
            .route_service("/mcp", mcp_service.clone())
            .route_service("/mcp/", mcp_service)
            .layer(middleware::from_fn_with_state(
                state.clone(),
                auth_middleware,
            ));
        api_and_ws = api_and_ws.merge(mcp_router);
    }

    let jobloom_router = Router::new()
        .route(
            "/_jobloom",
            axum::routing::get(|| async { axum::response::Redirect::permanent("/_jobloom/") }),
        )
        .nest(
            "/_jobloom/",
            crate::daemon::job_center::build_jobloom_router(state.jobloom.clone()),
        )
        .layer(middleware::from_fn_with_state(
            state.clone(),
            auth_middleware,
        ));

    let mut router = api_and_ws
        .fallback(crate::daemon::web_ui::serve_web_ui)
        .with_state(state.clone())
        .merge(jobloom_router)
        .layer(build_compression_layer())
        .layer(build_cors_layer(&state.settings.daemon))
        // 不记录带媒体票据的 query，也不采集 Authorization/Cookie。
        .layer(TraceLayer::new_for_http().make_span_with(|request: &Request| {
            tracing::debug_span!("http_request", method = %request.method(), path = %request.uri().path())
        }));

    if state.docs_mode() != crate::core::config::settings::DaemonDocsMode::Disabled {
        let docs_router = Router::new()
            .merge(SwaggerUi::new("/api/docs").url(
                "/api/openapi.json",
                crate::api::docs::MeloOpenApi::openapi(),
            ))
            .layer(middleware::from_fn_with_state(state.clone(), docs_guard));
        router = router.merge(docs_router);
    }

    router.layer(middleware::from_fn_with_state(state, origin_guard))
}

/// Axum 的 Query/Path/Json 提取失败默认是纯文本；保留状态并转为 API 壳，不回显请求体。
async fn normalize_rejection(response: Response) -> Response {
    let status = response.status();
    if matches!(
        status,
        StatusCode::BAD_REQUEST
            | StatusCode::UNPROCESSABLE_ENTITY
            | StatusCode::UNSUPPORTED_MEDIA_TYPE
            | StatusCode::PAYLOAD_TOO_LARGE
    ) && response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|h| h.to_str().ok())
        .is_some_and(|v| v.starts_with("text/plain"))
    {
        return ApiError {
            status,
            ..ApiError::invalid_request("invalid_request_parameters")
        }
        .into_response();
    }
    response
}

/// 仅对文本、脚本、样式、JSON 与 SVG 启用的安全 HTTP 压缩谓词。
///
/// 明确排除：
/// - `206 Partial Content` / `304 Not Modified` 等局部或空体响应；
/// - 含 `Cache-Control: no-transform` 的响应（如音频流）；
/// - `text/event-stream`（SSE / MCP 流）及音视频/图片等已压缩二进制资源；
/// - 小于 256 字节的极小响应体（避免压缩头反而增大体积）。
#[derive(Debug, Clone, Copy, Default)]
struct CompressibleTextPredicate;

impl Predicate for CompressibleTextPredicate {
    fn should_compress<B>(&self, response: &axum::http::Response<B>) -> bool {
        let status = response.status();
        if status == StatusCode::PARTIAL_CONTENT
            || status == StatusCode::NOT_MODIFIED
            || status == StatusCode::NO_CONTENT
        {
            return false;
        }
        let headers = response.headers();
        if headers
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.to_ascii_lowercase().contains("no-transform"))
        {
            return false;
        }
        if let Some(len) = headers
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok())
            && len < 256
        {
            return false;
        }
        let Some(content_type) = headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
        else {
            return false;
        };
        let mime = content_type
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if mime == "text/event-stream" {
            return false;
        }
        mime.starts_with("text/")
            || matches!(
                mime.as_str(),
                "application/json"
                    | "application/javascript"
                    | "application/xml"
                    | "application/manifest+json"
                    | "application/wasm"
                    | "image/svg+xml"
            )
            || mime.ends_with("+json")
            || mime.ends_with("+xml")
    }
}

/// 构建 HTTP 响应压缩中间件（启用 Gzip + Brotli，并仅压缩可收益文本与 JSON 负载）。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `CompressionLayer<CompressibleTextPredicate>`：挂接在路由上的压缩层
fn build_compression_layer() -> CompressionLayer<CompressibleTextPredicate> {
    CompressionLayer::new()
        .gzip(true)
        .br(true)
        .compress_when(CompressibleTextPredicate)
}

/// 构建 CORS 层（allowlist / 开发谓词 / 拒绝跨域）。
///
/// # 参数
/// - `daemon`：daemon 配置（host + cors_origins）
///
/// # 返回值
/// - `CorsLayer`：已配置 methods/headers/origin 的中间件
fn build_cors_layer(daemon: &DaemonSettings) -> CorsLayer {
    let mode = resolve_cors_mode(daemon);
    let allowlist = daemon.cors_origins.clone();
    let allow_origin = AllowOrigin::predicate(move |origin: &HeaderValue, _| {
        origin
            .to_str()
            .is_ok_and(|origin| is_cors_origin_allowed(mode, &allowlist, origin))
    });
    CorsLayer::new()
        .allow_origin(allow_origin)
        .allow_credentials(true)
        .expose_headers([
            HeaderName::from_static(MEDIA_TICKET_HEADER),
            HeaderName::from_static("mcp-session-id"),
            header::ACCEPT_RANGES,
            header::CONTENT_RANGE,
            header::CONTENT_LENGTH,
            header::CONTENT_DISPOSITION,
            header::ETAG,
        ])
        .allow_methods([
            Method::GET,
            Method::HEAD,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([
            header::AUTHORIZATION,
            header::CONTENT_TYPE,
            header::ACCEPT,
            HeaderName::from_static("mcp-session-id"),
            HeaderName::from_static("mcp-protocol-version"),
            HeaderName::from_static("last-event-id"),
            HeaderName::from_static("x-melo-client-id"),
            HeaderName::from_static("x-melo-playback-target"),
            header::RANGE,
        ])
}

/// 为 docs 与 openapi 路由执行访问控制。
///
/// # 参数
/// - `state`：应用状态
/// - `request`：原始请求
/// - `next`：后续中间件
///
/// # 返回值
/// - `Response`：中间件处理后的响应
async fn docs_guard(State(state): State<AppState>, request: Request, next: Next) -> Response {
    match state.docs_mode() {
        crate::core::config::settings::DaemonDocsMode::Disabled => {
            StatusCode::NOT_FOUND.into_response()
        }
        crate::core::config::settings::DaemonDocsMode::Local => {
            let Some(ConnectInfo(addr)) = request
                .extensions()
                .get::<ConnectInfo<std::net::SocketAddr>>()
                .cloned()
            else {
                return StatusCode::FORBIDDEN.into_response();
            };
            if !addr.ip().is_loopback() {
                return StatusCode::FORBIDDEN.into_response();
            }
            // local 模式：loopback 可匿名查看 docs，即使 auth.enabled。
            next.run(request).await
        }
        crate::core::config::settings::DaemonDocsMode::Network => {
            // network 模式：鉴权开启时要求 Bearer，避免 schema 暴露管理面。
            if state.settings.auth.enabled && !is_authorized(&state, request.headers()) {
                return ApiError::unauthorized().into_response();
            }
            next.run(request).await
        }
    }
}

#[cfg(test)]
mod tests;
