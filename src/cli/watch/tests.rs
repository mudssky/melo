use super::{
    WatchEventKind, build_ws_url, http_base_to_ws_base, parse_event_kinds, wrap_ndjson_event,
};

#[test]
fn parse_default_style_kinds() {
    let kinds = parse_event_kinds(&["library,playlists".to_string()]).unwrap();
    assert_eq!(
        kinds,
        vec![WatchEventKind::Library, WatchEventKind::Playlists]
    );
}

#[test]
fn parse_aliases_and_dedupe() {
    let kinds = parse_event_kinds(&[
        "library".to_string(),
        "lib".to_string(),
        "playlist".to_string(),
        "player".to_string(),
    ])
    .unwrap();
    assert_eq!(
        kinds,
        vec![
            WatchEventKind::Library,
            WatchEventKind::Playlists,
            WatchEventKind::Player
        ]
    );
}

#[test]
fn parse_rejects_unknown_kind() {
    let err = parse_event_kinds(&["tui".to_string()])
        .unwrap_err()
        .to_string();
    assert!(err.starts_with("unsupported_watch_event_kind:tui"));
}

#[test]
fn parse_rejects_empty() {
    let err = parse_event_kinds(&[]).unwrap_err().to_string();
    assert!(err.starts_with("missing_watch_events"));
}

#[test]
fn http_to_ws_conversion() {
    assert_eq!(
        http_base_to_ws_base("http://127.0.0.1:8787/"),
        "ws://127.0.0.1:8787"
    );
    assert_eq!(
        http_base_to_ws_base("https://example.com"),
        "wss://example.com"
    );
    assert_eq!(http_base_to_ws_base("ws://127.0.0.1:1"), "ws://127.0.0.1:1");
}

#[test]
fn build_ws_url_includes_path_and_token() {
    let url = build_ws_url(
        "http://127.0.0.1:9",
        WatchEventKind::Library,
        Some("secret"),
    );
    assert_eq!(url, "ws://127.0.0.1:9/api/ws/library?token=secret");
}

#[test]
fn wrap_ndjson_has_ok_stream_event() {
    let line = wrap_ndjson_event(
        "library",
        serde_json::json!({"type":"scan_completed","queued_count":2}),
    );
    assert_eq!(line["ok"], true);
    assert_eq!(line["stream"], "library");
    assert_eq!(line["event"]["type"], "scan_completed");
}
