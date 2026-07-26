use utoipa::openapi::security::{HttpAuthScheme, HttpBuilder, SecurityScheme};
use utoipa::{Modify, OpenApi};

/// 注入 HttpBearer 安全方案。
struct BearerSecurityAddon;

impl Modify for BearerSecurityAddon {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        if let Some(components) = openapi.components.as_mut() {
            components.add_security_scheme(
                "bearerAuth",
                SecurityScheme::Http(
                    HttpBuilder::new()
                        .scheme(HttpAuthScheme::Bearer)
                        .bearer_format("token")
                        .description(Some(
                            "静态 Bearer token（config auth.token 或环境变量 MELO_API_TOKEN）"
                                .to_string(),
                        ))
                        .build(),
                ),
            );
        }
    }
}

/// Melo daemon HTTP API 的 OpenAPI 聚合定义。
#[derive(OpenApi)]
#[openapi(
    paths(
        crate::api::system::health,
        crate::api::system::status,
        crate::api::system::shutdown,
        crate::api::system::config,
        crate::api::system::me,
        crate::api::system::clients_list,
        crate::api::system::clients_hello,
        crate::api::shares::create,
        crate::api::shares::list,
        crate::api::shares::revoke,
        crate::api::player::status,
        crate::api::player::play,
        crate::api::player::pause,
        crate::api::player::toggle,
        crate::api::player::stop,
        crate::api::player::next,
        crate::api::player::prev,
        crate::api::player::skip_next,
        crate::api::player::skip_prev,
        crate::api::player::set_volume,
        crate::api::player::mute,
        crate::api::player::unmute,
        crate::api::player::set_mode,
        crate::api::player::seek,
        crate::api::player_output::output_status,
        crate::api::player_output::output_acquire,
        crate::api::player_output::output_release,
        crate::api::player_output::output_heartbeat,
        crate::api::player_output::output_steal,
        crate::api::queue::add,
        crate::api::queue::insert,
        crate::api::queue::clear,
        crate::api::queue::play_index,
        crate::api::queue::select_index,
        crate::api::queue::remove,
        crate::api::queue::move_item,
        crate::api::bootstrap::show,
        crate::api::tasks::current,
        crate::api::source::list,
        crate::api::source::tracks,
        crate::api::track::content,
        crate::api::track::refresh,
        crate::api::open::open,
        crate::api::playlist::preview,
        crate::api::playlist::play,
        crate::api::playlist::play_command,
        crate::api::playlist::list,
        crate::api::playlist::show,
        crate::api::playlist::create,
        crate::api::playlist::delete,
        crate::api::playlist::rename,
        crate::api::playlist::add_songs,
        crate::api::playlist::remove_songs,
        crate::api::playlist::load,
        crate::api::playlist::sync,
        crate::api::tui::home,
        crate::api::ws::player_updates,
        crate::api::ws::playback_runtime_updates,
        crate::api::ws::tui_updates,
        crate::api::ws::library_updates,
        crate::api::ws::playlist_updates,
        crate::api::library::scan,
        crate::api::library::list_songs,
        crate::api::library::show_song,
        crate::api::library::list_artists,
        crate::api::library::list_albums,
        crate::api::library::search,
        crate::api::library::stats,
        crate::api::library::list_recent,
        crate::api::library::organize_preview,
        crate::api::library::organize_apply,
        crate::api::library::song_lyrics,
        crate::api::library::artwork,
        crate::api::library::song_artwork,
        crate::api::library_stream::stream_song
    ),
    components(
        schemas(
            crate::api::response::ApiResponse<crate::api::system::HealthResponse>,
            crate::api::response::ApiResponse<crate::api::system::DaemonStatusResponse>,
            crate::api::response::ApiResponse<crate::core::model::player::PlayerSnapshot>,
            crate::api::response::ApiResponse<crate::domain::open::service::OpenResponse>,
            crate::api::response::ApiResponse<crate::api::playlist::PlaylistPreviewResponse>,
            crate::api::response::ApiResponse<crate::core::model::tui::TuiSnapshot>,
            crate::api::response::ApiResponse<serde_json::Value>,
            crate::api::response::ApiResponse<crate::api::tasks::TasksCurrentResponse>,
            crate::api::tasks::TasksCurrentResponse,
            crate::core::model::runtime_task::RuntimeTaskSnapshot,
            crate::core::model::runtime_task::RuntimeTaskKind,
            crate::core::model::runtime_task::RuntimeTaskPhase,
            crate::api::system::HealthResponse,
            crate::api::system::DaemonStatusResponse,
            crate::api::system::MeResponse,
            crate::api::shares::CreateShareRequest,
            crate::api::shares::CreateShareResponse,
            crate::api::shares::ShareListItem,
            crate::api::response::ApiResponse<crate::api::shares::CreateShareResponse>,
            crate::api::response::ApiResponse<Vec<crate::api::shares::ShareListItem>>,
            crate::api::response::ApiResponse<crate::api::system::MeResponse>,
            crate::api::system::ClientHelloRequest,
            crate::api::system::ClientPresenceItem,
            crate::api::system::ClientPresenceListResponse,
            crate::api::response::ApiResponse<crate::api::system::ClientPresenceItem>,
            crate::api::response::ApiResponse<crate::api::system::ClientPresenceListResponse>,
            crate::api::player::PlayerVolumeRequest,
            crate::api::player::PlayerModeRequest,
            crate::api::player::SeekRequest,
            crate::api::player_output::OutputAcquireRequest,
            crate::api::player_output::OutputLockStatusResponse,
            crate::api::response::ApiResponse<crate::api::player_output::OutputLockStatusResponse>,
            crate::api::playlist::PlaylistPreviewQuery,
            crate::api::playlist::PlaylistPlayRequest,
            crate::api::playlist::PlaylistPlayCommandResponse,
            crate::api::playlist::PlaylistPreviewSong,
            crate::api::playlist::PlaylistPreviewResponse,
            crate::api::response::ApiResponse<crate::api::playlist::PlaylistPlayCommandResponse>,
            crate::api::response::ApiResponse<Vec<crate::api::playlist::PlaylistSummaryResponse>>,
            crate::api::response::ApiResponse<crate::api::playlist::PlaylistDetailResponse>,
            crate::api::response::ApiResponse<crate::api::playlist::PlaylistMutationResponse>,
            crate::api::response::ApiResponse<crate::api::playlist::PlaylistLoadResponse>,
            crate::api::response::ApiResponse<crate::api::playlist::PlaylistSyncResponse>,
            crate::api::playlist::PlaylistSummaryResponse,
            crate::api::playlist::PlaylistDetailResponse,
            crate::api::playlist::PlaylistCreateRequest,
            crate::api::playlist::PlaylistRenameRequest,
            crate::api::playlist::PlaylistSongsRequest,
            crate::api::playlist::PlaylistLoadQuery,
            crate::api::playlist::PlaylistLoadResponse,
            crate::api::playlist::PlaylistSyncQuery,
            crate::api::playlist::PlaylistSyncResponse,
            crate::api::playlist::PlaylistMutationResponse,
            crate::api::queue::QueueAddRequest,
            crate::api::queue::QueueIndexRequest,
            crate::api::queue::QueueInsertRequest,
            crate::api::queue::QueueRemoveRequest,
            crate::api::queue::QueueMoveRequest,
            crate::domain::open::service::OpenRequest,
            crate::domain::open::service::OpenResponse,
            crate::core::model::tui::TuiSnapshot,
            crate::core::model::tui::PlaylistBrowserSnapshot,
            crate::core::model::tui::PlaylistListItem,
            crate::core::model::tui::TuiViewKind,
            crate::core::model::player::PlayerSnapshot,
            crate::core::model::player::PlayerErrorInfo,
            crate::core::model::player::QueueItem,
            crate::core::model::player::NowPlayingSong,
            crate::api::response::ApiResponse<crate::api::library::LibraryScanResponse>,
            crate::api::response::ApiResponse<crate::api::library::LibrarySongPage>,
            crate::api::response::ApiResponse<crate::api::library::LibrarySongDetail>,
            crate::api::response::ApiResponse<Vec<crate::api::library::LibraryArtistItem>>,
            crate::api::response::ApiResponse<Vec<crate::api::library::LibraryAlbumItem>>,
            crate::api::response::ApiResponse<crate::api::library::LibraryStatsResponse>,
            crate::api::response::ApiResponse<crate::api::library::LibraryOrganizePreviewResponse>,
            crate::api::response::ApiResponse<crate::api::library::LibraryOrganizeApplyResponse>,
            crate::api::response::ApiResponse<crate::api::library::LibraryLyricsResponse>,
            crate::api::response::ApiResponse<crate::api::library::LibraryArtworkResponse>,
            crate::api::library::LibraryScanRequest,
            crate::api::library::LibraryScanResponse,
            crate::api::library::LibraryPageQuery,
            crate::api::library::LibrarySearchQuery,
            crate::api::library::LibraryRecentQuery,
            crate::api::library::LibraryRecentItem,
            crate::api::library::LibraryRecentResponse,
            crate::api::response::ApiResponse<crate::api::library::LibraryRecentResponse>,
            crate::api::library::LibrarySongSummary,
            crate::api::library::LibrarySongDetail,
            crate::api::library::LibrarySongPage,
            crate::api::library::LibraryArtistItem,
            crate::api::library::LibraryAlbumItem,
            crate::api::library::LibraryStatsResponse,
            crate::api::library::LibraryOrganizeRequest,
            crate::api::library::LibraryOrganizePreviewItem,
            crate::api::library::LibraryOrganizeSummary,
            crate::api::library::LibraryOrganizePreviewResponse,
            crate::api::library::LibraryOrganizeFailureItem,
            crate::api::library::LibraryOrganizeApplyResponse,
            crate::api::library::TimedLyricLineResponse,
            crate::api::library::LibraryLyricsResponse,
            crate::api::library::LibraryArtworkResponse,
            crate::api::response::ApiResponse<crate::core::model::playback_runtime::ClientBootstrapSnapshot>,
            crate::api::response::ApiResponse<crate::core::model::playback_runtime::PlaybackRuntimeSnapshot>,
            crate::api::response::ApiResponse<Vec<crate::core::model::tui::PlaylistListItem>>,
            crate::api::response::ApiResponse<Vec<crate::core::model::player::QueueItem>>,
            crate::api::response::ApiResponse<crate::core::model::track_content::TrackContentSnapshot>,
            crate::core::model::playback_runtime::ClientBootstrapSnapshot,
            crate::core::model::playback_runtime::PlaybackRuntimeSnapshot,
            crate::core::model::playback_mode::PlaybackMode,
            crate::core::model::track_content::TrackContentSnapshot,
            crate::core::model::track_content::ArtworkSummary,
            crate::core::model::track_content::LyricLine,
            crate::api::source::SourceTracksQuery,
            crate::api::track::TrackContentQuery
        )
    ),
    info(
        title = "Melo API",
        version = env!("CARGO_PKG_VERSION"),
        description = "Melo daemon 的命令型 HTTP API"
    ),
    modifiers(&BearerSecurityAddon),
    security(
        ("bearerAuth" = [])
    )
)]
pub struct MeloOpenApi;

/// 导出格式化后的 OpenAPI JSON 文本。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `String`：OpenAPI JSON
pub fn openapi_json() -> String {
    MeloOpenApi::openapi().to_pretty_json().unwrap()
}
