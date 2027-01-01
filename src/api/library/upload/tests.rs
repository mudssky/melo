use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use serde_json::Value;
use tower::ServiceExt;

use crate::core::config::settings::Settings;
use crate::daemon::app::AppState;
use crate::daemon::server::router;

use super::{resolve_collision_safe_destination, sanitize_upload_filename};

#[test]
fn sanitize_upload_filename_rejects_traversal_and_invalid_extensions() {
    assert!(sanitize_upload_filename("../evil.flac").is_err());
    assert!(sanitize_upload_filename("sub/dir/song.mp3").is_err());
    assert!(sanitize_upload_filename("sub\\song.mp3").is_err());
    assert!(sanitize_upload_filename(".hidden.flac").is_err());
    assert!(sanitize_upload_filename("track.exe").is_err());
    assert!(sanitize_upload_filename("track.txt").is_err());
    assert!(sanitize_upload_filename("no_extension").is_err());
    assert!(sanitize_upload_filename("").is_err());

    let (name, stem, ext) = sanitize_upload_filename("晴天.FLAC").expect("valid flac");
    assert_eq!(name, "晴天.FLAC");
    assert_eq!(stem, "晴天");
    assert_eq!(ext, "flac");

    for allowed in [
        "a.flac", "a.mp3", "a.m4a", "a.aac", "a.ogg", "a.opus", "a.wav", "a.aiff", "a.aif",
        "a.alac", "a.wma", "a.ape", "a.wv",
    ] {
        assert!(
            sanitize_upload_filename(allowed).is_ok(),
            "{allowed} should be allowed"
        );
    }
}

#[test]
fn resolve_collision_safe_destination_handles_idempotency_and_suffix() {
    let dir = tempfile::tempdir().unwrap();
    let payload_a = b"audio-bytes-version-1";
    let payload_b = b"audio-bytes-version-2-different";

    let (p1, n1, existed1) =
        resolve_collision_safe_destination(dir.path(), "demo.flac", "demo", "flac", payload_a)
            .unwrap();
    assert_eq!(n1, "demo.flac");
    assert!(!existed1);
    std::fs::write(&p1, payload_a).unwrap();

    // 相同文件名且内容相同 -> 幂等复用
    let (p_same, n_same, existed_same) =
        resolve_collision_safe_destination(dir.path(), "demo.flac", "demo", "flac", payload_a)
            .unwrap();
    assert_eq!(p_same, p1);
    assert_eq!(n_same, "demo.flac");
    assert!(existed_same);

    // 相同文件名但内容不同 -> 自动编号 (2)
    let (p2, n2, existed2) =
        resolve_collision_safe_destination(dir.path(), "demo.flac", "demo", "flac", payload_b)
            .unwrap();
    assert_eq!(n2, "demo (2).flac");
    assert_eq!(p2, dir.path().join("demo (2).flac"));
    assert!(!existed2);
}

#[tokio::test]
async fn upload_audio_endpoint_validates_saves_indexes_and_handles_collisions() {
    let tmp = tempfile::tempdir().unwrap();
    let lib_dir = tmp.path().join("Music");
    std::fs::create_dir_all(&lib_dir).unwrap();

    let settings = Settings::for_test(tmp.path().join("melo.db"));
    let state = AppState::for_test_with_settings(settings).await;
    state
        .library
        .repository()
        .upsert_library_root(&lib_dir.to_string_lossy(), Some("主库"), false, true, false)
        .await
        .unwrap();

    let app = router(state.clone());

    // 1. 拒绝非法扩展名
    let bad_ext_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/library/upload?filename=script.sh")
                .body(Body::from("echo hi"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_ext_resp.status(), StatusCode::BAD_REQUEST);

    // 2. 拒绝路径穿越
    let traversal_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/library/upload?filename=..%2Fescape.flac")
                .body(Body::from("fake-flac"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(traversal_resp.status(), StatusCode::BAD_REQUEST);

    // 3. 上传合法音频并立即索引入库
    let audio_bytes = b"FLAC-test-payload-001".to_vec();
    let ok_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/library/upload?filename=Morning.flac")
                .body(Body::from(audio_bytes.clone()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ok_resp.status(), StatusCode::OK);
    let body = to_bytes(ok_resp.into_body(), usize::MAX).await.unwrap();
    let env: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(env["code"], 0);
    let song_id = env["data"]["song_id"].as_i64().unwrap();
    assert!(song_id > 0);
    assert_eq!(env["data"]["filename"], "Morning.flac");
    assert_eq!(env["data"]["size_bytes"], audio_bytes.len() as u64);
    assert_eq!(env["data"]["already_existed"], false);
    assert!(lib_dir.join("Morning.flac").is_file());

    // 确认曲库立即可查
    let songs = state.library.repository().list_songs().await.unwrap();
    assert_eq!(songs.len(), 1);
    assert_eq!(songs[0].id, song_id);

    // 4. 重复上传同内容 -> already_existed = true
    let dup_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/library/upload?filename=Morning.flac")
                .body(Body::from(audio_bytes))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dup_resp.status(), StatusCode::OK);
    let dup_body = to_bytes(dup_resp.into_body(), usize::MAX).await.unwrap();
    let dup_env: Value = serde_json::from_slice(&dup_body).unwrap();
    assert_eq!(dup_env["data"]["already_existed"], true);
    assert_eq!(dup_env["data"]["song_id"], song_id);

    // 5. 同名但不同内容 -> 自动生成 Morning (2).flac 并独立入库
    let alt_resp = app
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/library/upload?filename=Morning.flac")
                .body(Body::from(b"FLAC-test-payload-002-new".to_vec()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(alt_resp.status(), StatusCode::OK);
    let alt_body = to_bytes(alt_resp.into_body(), usize::MAX).await.unwrap();
    let alt_env: Value = serde_json::from_slice(&alt_body).unwrap();
    assert_eq!(alt_env["data"]["already_existed"], false);
    assert_eq!(alt_env["data"]["filename"], "Morning (2).flac");
    assert!(lib_dir.join("Morning (2).flac").is_file());
    assert_eq!(
        state.library.repository().list_songs().await.unwrap().len(),
        2
    );
}
