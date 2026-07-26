use axum::http::HeaderMap;

use crate::api::playback_scope::{PlaybackScope, resolve_playback_scope};

fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
    let mut map = HeaderMap::new();
    for (name, value) in pairs {
        map.insert(
            axum::http::HeaderName::from_bytes(name.as_bytes()).unwrap(),
            axum::http::HeaderValue::from_str(value).unwrap(),
        );
    }
    map
}
#[test]
fn legacy_without_headers_is_server_scope() {
    assert_eq!(
        resolve_playback_scope(&HeaderMap::new()).unwrap(),
        PlaybackScope::Server
    );
}

#[test]
fn client_id_alone_selects_client_scope() {
    let headers = headers(&[("x-melo-client-id", "550e8400-e29b-41d4-a716-446655440000")]);
    assert_eq!(
        resolve_playback_scope(&headers).unwrap(),
        PlaybackScope::Client("550e8400-e29b-41d4-a716-446655440000".to_string())
    );
}

#[test]
fn explicit_server_target_overrides_client_id() {
    let headers = headers(&[
        ("x-melo-client-id", "client-a"),
        ("x-melo-playback-target", "server"),
    ]);
    assert_eq!(
        resolve_playback_scope(&headers).unwrap(),
        PlaybackScope::Server
    );
}

#[test]
fn explicit_client_target_requires_client_id() {
    let headers = headers(&[("x-melo-playback-target", "client")]);
    assert!(resolve_playback_scope(&headers).is_err());
}

#[test]
fn invalid_client_id_chars_are_rejected() {
    let headers = headers(&[("x-melo-client-id", "bad id!")]);
    assert!(resolve_playback_scope(&headers).is_err());
}
