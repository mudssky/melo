use std::net::IpAddr;

use axum::Router;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderName, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::trace::TraceLayer;
use utoipa::OpenApi;
use utoipa_swagger_ui::SwaggerUi;

use crate::api::error::ApiError;
use crate::core::config::settings::DaemonSettings;
use crate::daemon::app::AppState;
use crate::daemon::auth::{auth_middleware, is_authorized};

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
    match mode {
        CorsMode::Allowlist => allowlist.iter().any(|item| item == origin),
        CorsMode::DevPredicate => is_dev_cors_origin(origin),
        CorsMode::DenyCrossOrigin => false,
    }
}

/// 本地开发 Origin 谓词（Vite / Tauri / 空 origin 壳）。
///
/// # 参数
/// - `origin`：请求 Origin
///
/// # 返回值
/// - `bool`：匹配开发白名单时为 true
pub fn is_dev_cors_origin(origin: &str) -> bool {
    origin.starts_with("http://localhost")
        || origin.starts_with("https://localhost")
        || origin.starts_with("http://127.0.0.1")
        || origin.starts_with("https://127.0.0.1")
        || origin.starts_with("http://tauri.localhost")
        || origin.starts_with("https://tauri.localhost")
        || origin.starts_with("tauri://")
        || origin.starts_with("asset://")
        || origin == "null"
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
    let protected = Router::new()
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
            "/api/playlists/{name}",
            axum::routing::get(crate::api::playlist::show).delete(crate::api::playlist::delete),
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
            "/api/library/songs/{id}/tags",
            axum::routing::patch(crate::api::library::update_song_tags),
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
            "/api/library/artists",
            axum::routing::get(crate::api::library::list_artists),
        )
        .route(
            "/api/library/albums",
            axum::routing::get(crate::api::library::list_albums),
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
        )
        .layer(middleware::from_fn_with_state(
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

    let mut router = public
        .merge(protected)
        .merge(websocket)
        .fallback(crate::daemon::web_ui::serve_web_ui)
        .layer(build_cors_layer(&state.settings.daemon))
        .layer(TraceLayer::new_for_http())
        .with_state(state.clone());

    if state.docs_mode() != crate::core::config::settings::DaemonDocsMode::Disabled {
        let docs_router = Router::new()
            .merge(SwaggerUi::new("/api/docs").url(
                "/api/openapi.json",
                crate::api::docs::MeloOpenApi::openapi(),
            ))
            .layer(middleware::from_fn_with_state(state.clone(), docs_guard));
        router = router.merge(docs_router);
    }

    router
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
    let allow_origin = match mode {
        CorsMode::Allowlist => {
            let values: Vec<HeaderValue> = allowlist
                .iter()
                .filter_map(|origin| HeaderValue::from_str(origin).ok())
                .collect();
            AllowOrigin::list(values)
        }
        CorsMode::DevPredicate => AllowOrigin::predicate(|origin: &HeaderValue, _| {
            origin.to_str().map(is_dev_cors_origin).unwrap_or(false)
        }),
        // 空列表：不反射任何 Origin，迫使运维填写 cors_origins。
        CorsMode::DenyCrossOrigin => AllowOrigin::list(Vec::<HeaderValue>::new()),
    };

    CorsLayer::new()
        .allow_origin(allow_origin)
        .allow_methods([
            Method::GET,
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
            HeaderName::from_static("x-melo-client-id"),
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
            if state.settings.auth.enabled
                && !is_authorized(&state.settings.auth, request.headers())
            {
                return ApiError::unauthorized().into_response();
            }
            next.run(request).await
        }
    }
}

#[cfg(test)]
mod tests;
