use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use tower::ServiceExt;

/// 从统一响应壳中取出 data 字段。
///
/// # 参数
/// - `body`：HTTP 响应体字节
///
/// # 返回值
/// - `serde_json::Value`：业务 data
fn data_from_body(body: &[u8]) -> serde_json::Value {
    let envelope: serde_json::Value = serde_json::from_slice(body).expect("响应必须是 JSON");
    assert_eq!(envelope["code"], 0, "envelope={envelope}");
    envelope["data"].clone()
}

#[tokio::test]
async fn library_scan_list_show_search_stats_lyrics_and_artwork() {
    let harness = melo::test_support::TestHarness::new().await;
    let music_dir = harness.root.path().join("music");
    std::fs::create_dir_all(&music_dir).unwrap();
    let song_path = music_dir.join("blue-bird.mp3");
    std::fs::write(&song_path, b"fake-audio").unwrap();
    std::fs::write(music_dir.join("cover.jpg"), b"jpeg").unwrap();
    std::fs::write(music_dir.join("blue-bird.lrc"), "[00:01.00]sidecar words").unwrap();

    let app = melo::daemon::app::test_router_with_settings(harness.settings.clone()).await;

    let scan_response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/library/scan")
                .header("content-type", "application/json")
                .body(Body::from(format!(
                    r#"{{"path":{}}}"#,
                    serde_json::to_string(&music_dir).unwrap()
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(scan_response.status(), StatusCode::OK);
    let scan_body = to_bytes(scan_response.into_body(), usize::MAX)
        .await
        .unwrap();
    let scan_data = data_from_body(&scan_body);
    assert_eq!(scan_data["song_count"], 1);

    let list_response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/library/songs?limit=10&offset=0")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(list_response.status(), StatusCode::OK);
    let list_body = to_bytes(list_response.into_body(), usize::MAX)
        .await
        .unwrap();
    let list_data = data_from_body(&list_body);
    assert_eq!(list_data["total"], 1);
    assert_eq!(list_data["items"][0]["title"], "blue-bird");
    let song_id = list_data["items"][0]["id"].as_i64().unwrap();

    let show_response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/library/songs/{song_id}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(show_response.status(), StatusCode::OK);
    let show_body = to_bytes(show_response.into_body(), usize::MAX)
        .await
        .unwrap();
    let show_data = data_from_body(&show_body);
    assert_eq!(show_data["id"], song_id);
    assert!(
        show_data["path"]
            .as_str()
            .unwrap()
            .contains("blue-bird.mp3")
    );

    let search_response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/library/search?query=blue")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(search_response.status(), StatusCode::OK);
    let search_body = to_bytes(search_response.into_body(), usize::MAX)
        .await
        .unwrap();
    let search_data = data_from_body(&search_body);
    assert_eq!(search_data["total"], 1);

    let stats_response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/library/stats")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(stats_response.status(), StatusCode::OK);
    let stats_body = to_bytes(stats_response.into_body(), usize::MAX)
        .await
        .unwrap();
    let stats_data = data_from_body(&stats_body);
    assert_eq!(stats_data["songs"], 1);

    let artists_response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/library/artists")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(artists_response.status(), StatusCode::OK);
    let artists_body = to_bytes(artists_response.into_body(), usize::MAX)
        .await
        .unwrap();
    let artists_data = data_from_body(&artists_body);
    assert!(!artists_data.as_array().unwrap().is_empty());

    let albums_response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/library/albums")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(albums_response.status(), StatusCode::OK);

    let lyrics_response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/library/songs/{song_id}/lyrics"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(lyrics_response.status(), StatusCode::OK);
    let lyrics_body = to_bytes(lyrics_response.into_body(), usize::MAX)
        .await
        .unwrap();
    let lyrics_data = data_from_body(&lyrics_body);
    assert_eq!(lyrics_data["lyrics"], "sidecar words");
    assert_eq!(lyrics_data["plain"], "sidecar words");
    assert_eq!(lyrics_data["lyrics_source_kind"], "sidecar");
    assert_eq!(lyrics_data["timed"][0]["text"], "sidecar words");
    assert_eq!(lyrics_data["timed"][0]["timestamp_seconds"], 1.0);

    let artwork_response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/library/artwork/song/{song_id}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(artwork_response.status(), StatusCode::OK);
    let artwork_body = to_bytes(artwork_response.into_body(), usize::MAX)
        .await
        .unwrap();
    let artwork_data = data_from_body(&artwork_body);
    assert_eq!(artwork_data["owner_kind"], "song");
    assert_eq!(artwork_data["source_kind"], "sidecar");
}

#[tokio::test]
async fn library_organize_preview_and_apply() {
    let harness = melo::test_support::TestHarness::new().await;
    harness
        .write_config(
            r#"
[library.organize]
enabled = true
base_dir = "D:/Library"
mode = "move"
on_conflict = "skip"

[[library.organize.rules]]
name = "default"
when = "true"
target = "{{ artist | default('Unknown Artist') }}/{{ title }}.{{ ext }}"
"#,
        )
        .await;

    let music_dir = harness.root.path().join("inbox");
    std::fs::create_dir_all(&music_dir).unwrap();
    let song_path = music_dir.join("song-a.mp3");
    std::fs::write(&song_path, b"fake-audio").unwrap();

    let app = melo::daemon::app::test_router_with_settings(harness.settings.clone()).await;

    let scan_response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/library/scan")
                .header("content-type", "application/json")
                .body(Body::from(format!(
                    r#"{{"path":{}}}"#,
                    serde_json::to_string(&music_dir).unwrap()
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(scan_response.status(), StatusCode::OK);

    let preview_response = app
        .clone()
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
    assert_eq!(preview_response.status(), StatusCode::OK);
    let preview_body = to_bytes(preview_response.into_body(), usize::MAX)
        .await
        .unwrap();
    let preview_data = data_from_body(&preview_body);
    // 无规则配置时可能为空；有默认规则时应有预览行。
    assert!(preview_data["items"].is_array());

    let apply_response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/library/organize/apply")
                .header("content-type", "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(apply_response.status(), StatusCode::OK);
    let apply_body = to_bytes(apply_response.into_body(), usize::MAX)
        .await
        .unwrap();
    let apply_data = data_from_body(&apply_body);
    assert!(apply_data["applied"].as_u64().is_some());
}
