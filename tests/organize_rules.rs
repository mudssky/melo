use std::sync::LazyLock;

use tokio::sync::Mutex;

/// 串行化本文件测试：避免并行抢 MELO_CONFIG 导致 Settings::load 串库。
static TEST_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

#[tokio::test]
async fn organize_preview_uses_first_matching_rule_and_moves_sidecar_lyrics() {
    let _guard = TEST_LOCK.lock().await;
    let harness = melo::test_support::TestHarness::new().await;

    let song_path = harness.write_song_file("incoming/blue-bird.flac").await;
    harness
        .write_file("incoming/blue-bird.lrc", "[00:01.00]fly high")
        .await;
    harness
        .seed_scanned_song_with_sidecar("Blue Bird", "Ikimono-gakari", "AnimeSongs", &song_path)
        .await;

    harness
        .write_config(
            r#"
        [library.organize]
        base_dir = "D:/Library"
        conflict_policy = "first_match"

        [[library.organize.rules]]
        name = "anime"
        priority = 100
        match = { static_playlist = "AnimeSongs" }
        template = "AnimeSongs/{{ title|sanitize }} - {{ artist|sanitize }}"
        "#,
        )
        .await;

    let preview = harness
        .library_service()
        .preview_organize(None)
        .await
        .unwrap();
    assert_eq!(preview[0].rule_name, "anime");
    assert!(!preview[0].conflict);
    assert!(!preview[0].skipped);
    assert!(
        preview[0]
            .target_path
            .ends_with("AnimeSongs/Blue Bird - Ikimono-gakari.flac")
    );

    let result = harness
        .library_service()
        .apply_organize(None, None)
        .await
        .unwrap();
    assert_eq!(result.applied, 1, "failed={:?}", result.failed);
    assert!(result.failed.is_empty());
    assert!(
        harness
            .file_exists("AnimeSongs/Blue Bird - Ikimono-gakari.flac")
            .await
    );
    assert!(
        harness
            .file_exists("AnimeSongs/Blue Bird - Ikimono-gakari.lrc")
            .await
    );
}

#[tokio::test]
async fn organize_apply_reports_conflict_without_overwrite() {
    let _guard = TEST_LOCK.lock().await;
    let harness = melo::test_support::TestHarness::new().await;

    let song_path = harness.write_song_file("incoming/blue-bird.flac").await;
    harness
        .seed_scanned_song_with_sidecar("Blue Bird", "Ikimono-gakari", "AnimeSongs", &song_path)
        .await;

    harness
        .write_config(
            r#"
        [library.organize]
        base_dir = "D:/Library"
        conflict_policy = "first_match"

        [[library.organize.rules]]
        name = "anime"
        priority = 100
        match = { static_playlist = "AnimeSongs" }
        template = "AnimeSongs/{{ title|sanitize }} - {{ artist|sanitize }}"
        "#,
        )
        .await;

    // 预置冲突目标（与 render 后路径一致，位于 organize base_dir 下）
    harness
        .write_file(
            "AnimeSongs/Blue Bird - Ikimono-gakari.flac",
            b"already-here",
        )
        .await;

    let preview = harness
        .library_service()
        .preview_organize(None)
        .await
        .unwrap();
    assert_eq!(preview.len(), 1);
    assert!(
        preview[0].conflict,
        "target should conflict: {:?}",
        preview[0]
    );

    let result = harness
        .library_service()
        .apply_organize(None, Some("anime"))
        .await
        .unwrap();
    assert_eq!(result.applied, 0);
    assert_eq!(result.failed.len(), 1);
    assert_eq!(result.failed[0].error, "target_exists");
    assert!(song_path.exists());
}

#[tokio::test]
async fn organize_api_preview_includes_summary() {
    let _guard = TEST_LOCK.lock().await;
    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    let harness = melo::test_support::TestHarness::new().await;
    let song_path = harness.write_song_file("incoming/blue-bird.flac").await;
    harness
        .seed_scanned_song_with_sidecar("Blue Bird", "Ikimono-gakari", "AnimeSongs", &song_path)
        .await;
    harness
        .write_config(
            r#"
        [library.organize]
        base_dir = "D:/Library"
        conflict_policy = "first_match"
        [[library.organize.rules]]
        name = "anime"
        priority = 100
        match = { static_playlist = "AnimeSongs" }
        template = "AnimeSongs/{{ title|sanitize }} - {{ artist|sanitize }}"
        "#,
        )
        .await;

    // test_router 用 harness.settings；库服务也需读到 MELO_CONFIG 中的 rules。
    let app = melo::daemon::app::test_router_with_settings(harness.settings.clone()).await;
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/library/organize/preview")
                .header("content-type", "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["code"], 0);
    assert!(
        json["data"]["summary"]["total"].as_u64().unwrap() >= 1,
        "body={json}"
    );
    assert!(json["data"]["items"][0]["target_path"].is_string());
    assert!(json["data"]["items"][0]["conflict"].is_boolean());
}
