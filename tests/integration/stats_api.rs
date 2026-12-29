use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use tower::ServiceExt;

fn data_from_body(body: &[u8]) -> serde_json::Value {
    let envelope: serde_json::Value = serde_json::from_slice(body).expect("响应必须是 JSON");
    assert_eq!(envelope["code"], 0, "envelope={envelope}");
    envelope["data"].clone()
}

#[tokio::test]
async fn stats_play_events_song_context_overview_and_devices_api() {
    let harness = melo::test_support::TestHarness::new().await;
    let music_dir = harness.root.path().join("music");
    std::fs::create_dir_all(&music_dir).unwrap();
    std::fs::write(music_dir.join("alpha.mp3"), b"fake-audio-1").unwrap();
    std::fs::write(music_dir.join("beta.mp3"), b"fake-audio-2").unwrap();

    let app = melo::daemon::app::test_router_with_settings(harness.settings.clone()).await;

    let scan_resp = app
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
    assert_eq!(scan_resp.status(), StatusCode::OK);

    let songs_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/library/songs?limit=10&offset=0")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let songs_body = to_bytes(songs_resp.into_body(), usize::MAX).await.unwrap();
    let songs_data = data_from_body(&songs_body);
    let song_id_1 = songs_data["items"][0]["id"].as_i64().unwrap();
    let song_id_2 = songs_data["items"][1]["id"].as_i64().unwrap();

    // 1. 上报一条完整听完事件
    let record_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/stats/play-events")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "song_id": song_id_1,
                        "context_kind": "playlist",
                        "context_key": "playlist:工作日精选",
                        "context_label": "歌单 · 工作日精选",
                        "device_id": "web-dev-01",
                        "device_default_name": "Edge · Windows",
                        "client_kind": "web",
                        "platform": "Windows",
                        "output_target": "browser",
                        "stream_quality": "balanced",
                        "listened_seconds": 175.0,
                        "track_duration_seconds": 180.0,
                        "naturally_ended": true
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(record_resp.status(), StatusCode::OK);
    let record_body = to_bytes(record_resp.into_body(), usize::MAX).await.unwrap();
    let recorded = data_from_body(&record_body);
    assert_eq!(recorded["effective_play"], true);
    assert_eq!(recorded["completed"], true);

    // 2. 给设备起昵称并校验同步反映到单曲足迹中
    let rename_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/devices/web-dev-01")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "nickname": "主力台式机"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rename_resp.status(), StatusCode::OK);
    let rename_body = to_bytes(rename_resp.into_body(), usize::MAX).await.unwrap();
    let renamed = data_from_body(&rename_body);
    assert_eq!(renamed["display_name"], "主力台式机");

    // 3. 单曲足迹查询
    let song_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/stats/songs/{song_id_1}?limit=10"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(song_resp.status(), StatusCode::OK);
    let song_body = to_bytes(song_resp.into_body(), usize::MAX).await.unwrap();
    let song_stats = data_from_body(&song_body);
    assert_eq!(song_stats["total_plays"], 1);
    assert_eq!(song_stats["completed_plays"], 1);
    assert_eq!(song_stats["first_played_device"], "主力台式机");
    assert_eq!(song_stats["events"].as_array().unwrap().len(), 1);

    // 4. 歌单上下文统计（探索度 1/2）
    let ctx_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/stats/context")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "context_kind": "playlist",
                        "context_key": "playlist:工作日精选",
                        "song_ids": [song_id_1, song_id_2]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ctx_resp.status(), StatusCode::OK);
    let ctx_body = to_bytes(ctx_resp.into_body(), usize::MAX).await.unwrap();
    let ctx_stats = data_from_body(&ctx_body);
    assert_eq!(ctx_stats["total_tracks"], 2);
    assert_eq!(ctx_stats["heard_tracks"], 1);
    assert_eq!(ctx_stats["context_plays"], 1);

    // 5. 全局总览与设备列表
    let overview_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/stats/overview?range=year")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(overview_resp.status(), StatusCode::OK);
    let overview_body = to_bytes(overview_resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let overview = data_from_body(&overview_body);
    assert_eq!(overview["total_plays"], 1);
    assert_eq!(overview["completed_plays"], 1);

    let devices_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/devices")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(devices_resp.status(), StatusCode::OK);
    let devices_body = to_bytes(devices_resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let devices = data_from_body(&devices_body);
    assert_eq!(devices.as_array().unwrap().len(), 1);
}
