use axum::Router;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::trace::TraceLayer;
use utoipa::OpenApi;
use utoipa_swagger_ui::SwaggerUi;

use crate::api::error::ApiError;
use crate::daemon::app::AppState;
use crate::daemon::auth::{auth_middleware, is_authorized};

/// 构建 daemon 路由。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Router`：Axum 路由
pub fn router(state: AppState) -> Router {
    // health 保持匿名，便于反代探活。
    let public = Router::new().route(
        "/api/system/health",
        axum::routing::get(crate::api::system::health),
    );

    // HTTP 业务路由走 Bearer 中间件；WS 在 handler 内按统一三通道鉴权。
    let protected = Router::new()
        .route(
            "/api/bootstrap",
            axum::routing::get(crate::api::bootstrap::show),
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
            axum::routing::get(crate::api::library_stream::stream_song),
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
            "/api/library/organize/preview",
            axum::routing::post(crate::api::library::organize_preview),
        )
        .route(
            "/api/library/organize/apply",
            axum::routing::post(crate::api::library::organize_apply),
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
        );

    let mut router = public
        .merge(protected)
        .merge(websocket)
        .layer(build_cors_layer())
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

/// 构建允许本地 Web / Tauri WebView 跨域访问的 CORS 层。
///
/// daemon 默认只绑 loopback，放宽 origin 便于 dev Vite 与桌面壳共用同一 API。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `CorsLayer`：已配置 methods/headers/origin 的中间件
fn build_cors_layer() -> CorsLayer {
    let allow_origin = AllowOrigin::predicate(|origin: &HeaderValue, _| {
        let Ok(origin) = origin.to_str() else {
            return false;
        };
        origin.starts_with("http://localhost")
            || origin.starts_with("https://localhost")
            || origin.starts_with("http://127.0.0.1")
            || origin.starts_with("https://127.0.0.1")
            || origin.starts_with("http://tauri.localhost")
            || origin.starts_with("https://tauri.localhost")
            || origin.starts_with("tauri://")
            || origin.starts_with("asset://")
            || origin == "null"
    });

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
        .allow_headers(tower_http::cors::Any)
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
