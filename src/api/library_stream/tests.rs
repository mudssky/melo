use axum::http::{HeaderMap, HeaderValue, header};

use super::{ByteRange, parse_byte_range, parse_byte_range_str, resolve_safe_audio_path};

#[test]
fn resolve_safe_audio_path_rejects_parent_dir_components() {
    let err = resolve_safe_audio_path("/tmp/music/../secret.mp3").unwrap_err();
    assert_eq!(err.code, 1403);
    assert_eq!(err.msg, "stream_path_traversal");
}

#[test]
fn resolve_safe_audio_path_rejects_empty() {
    let err = resolve_safe_audio_path("   ").unwrap_err();
    assert_eq!(err.code, 1001);
    assert_eq!(err.msg, "stream_path_empty");
}

#[test]
fn resolve_safe_audio_path_accepts_existing_file() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("track.mp3");
    std::fs::write(&file, b"audio-bytes").unwrap();
    let resolved = resolve_safe_audio_path(file.to_str().unwrap()).unwrap();
    assert!(resolved.ends_with("track.mp3"));
    assert!(resolved.is_file());
}

#[test]
fn parse_byte_range_full_and_suffix() {
    assert_eq!(
        parse_byte_range_str("bytes=0-9", 100).unwrap(),
        Some(ByteRange { start: 0, end: 9 })
    );
    assert_eq!(
        parse_byte_range_str("bytes=10-", 100).unwrap(),
        Some(ByteRange { start: 10, end: 99 })
    );
    assert_eq!(
        parse_byte_range_str("bytes=-10", 100).unwrap(),
        Some(ByteRange { start: 90, end: 99 })
    );
}

#[test]
fn parse_byte_range_rejects_out_of_bounds() {
    let err = parse_byte_range_str("bytes=100-200", 100).unwrap_err();
    assert_eq!(err.status, axum::http::StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(err.code, 1416);
}

#[test]
fn parse_byte_range_from_headers() {
    let mut headers = HeaderMap::new();
    headers.insert(header::RANGE, HeaderValue::from_static("bytes=2-4"));
    let range = parse_byte_range(&headers, 10).unwrap().unwrap();
    assert_eq!(range, ByteRange { start: 2, end: 4 });
    assert_eq!(range.byte_len(), 3);
}
