use axum::http::Method;

use super::{is_admin, requires_admin};
use crate::daemon::auth::AuthRole;

#[test]
fn is_admin_only_for_admin_role() {
    assert!(is_admin(AuthRole::Admin));
    assert!(!is_admin(AuthRole::Listener));
}

#[test]
fn admin_only_routes_cover_scan_organize_shutdown_playlist_writes() {
    assert!(requires_admin(&Method::POST, "/api/library/scan"));
    assert!(requires_admin(
        &Method::POST,
        "/api/library/organize/preview"
    ));
    assert!(requires_admin(&Method::POST, "/api/library/organize/apply"));
    assert!(requires_admin(&Method::POST, "/api/system/shutdown"));
    assert!(requires_admin(&Method::POST, "/api/playlists"));
    assert!(requires_admin(&Method::POST, "/api/playlists/sync"));
    assert!(requires_admin(&Method::DELETE, "/api/playlists/fav"));
    assert!(requires_admin(
        &Method::POST,
        "/api/playlists/fav/rename"
    ));
    assert!(requires_admin(&Method::POST, "/api/playlists/fav/add"));
    assert!(requires_admin(
        &Method::POST,
        "/api/playlists/fav/remove"
    ));
}

#[test]
fn listener_may_read_library_and_control_playback() {
    assert!(!requires_admin(&Method::GET, "/api/library/songs"));
    assert!(!requires_admin(
        &Method::GET,
        "/api/library/songs/1/stream"
    ));
    assert!(!requires_admin(&Method::GET, "/api/playlists"));
    assert!(!requires_admin(&Method::GET, "/api/playlists/fav"));
    assert!(!requires_admin(
        &Method::POST,
        "/api/playlists/fav/load"
    ));
    assert!(!requires_admin(&Method::POST, "/api/playlists/play"));
    assert!(!requires_admin(&Method::POST, "/api/player/play"));
    assert!(!requires_admin(&Method::POST, "/api/queue/add"));
    assert!(!requires_admin(&Method::GET, "/api/system/config"));
    assert!(!requires_admin(&Method::GET, "/api/system/me"));
}
