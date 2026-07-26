use axum::http::Method;

use super::{enforce_share_scope, is_admin, requires_admin};
use crate::daemon::auth::{AuthRole, SharePrincipal};

#[test]
fn is_admin_only_for_admin_role() {
    assert!(is_admin(AuthRole::Admin));
    assert!(!is_admin(AuthRole::Listener));
}

#[test]
fn admin_only_routes_cover_scan_and_shares() {
    assert!(requires_admin(&Method::POST, "/api/library/scan"));
    assert!(requires_admin(&Method::POST, "/api/shares"));
    assert!(requires_admin(&Method::GET, "/api/shares"));
    assert!(requires_admin(&Method::DELETE, "/api/shares/abc"));
    assert!(!requires_admin(&Method::GET, "/api/library/songs"));
}

#[test]
fn playlist_share_blocks_full_library_list() {
    let share = SharePrincipal {
        id: "s1".into(),
        scope_kind: "playlist".into(),
        scope_ref: Some("fav".into()),
    };
    assert!(enforce_share_scope(&share, &Method::GET, "/api/library/songs").is_err());
    assert!(enforce_share_scope(&share, &Method::GET, "/api/playlists/fav").is_ok());
    assert!(enforce_share_scope(&share, &Method::POST, "/api/player/play").is_ok());
    assert!(enforce_share_scope(&share, &Method::GET, "/api/playlists/other").is_err());
}

#[test]
fn library_share_allows_library_reads() {
    let share = SharePrincipal {
        id: "s1".into(),
        scope_kind: "library".into(),
        scope_ref: None,
    };
    assert!(enforce_share_scope(&share, &Method::GET, "/api/library/songs").is_ok());
}
