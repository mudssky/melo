use std::path::PathBuf;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use base64::Engine as _;
use tower::ServiceExt;

fn fixture_mp3() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/full_test.mp3")
}

fn tiny_png_data_url() -> String {
    let img = image::RgbaImage::from_pixel(2, 2, image::Rgba([24, 144, 255, 255]));
    let mut buf = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut buf, image::ImageFormat::Png)
        .expect("encode png");
    format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(buf.into_inner())
    )
}

fn data_from_body(body: &[u8]) -> serde_json::Value {
    let envelope: serde_json::Value = serde_json::from_slice(body).expect("响应必须是 JSON");
    assert_eq!(envelope["code"], 0, "envelope={envelope}");
    envelope["data"].clone()
}

#[tokio::test]
async fn sidecar_save_scan_pack_and_word_synced_lyrics_api() {
    let harness = melo::test_support::TestHarness::new().await;
    let music_dir = harness.root.path().join("music");
    std::fs::create_dir_all(&music_dir).unwrap();
    let track_path = music_dir.join("Hero.mp3");
    std::fs::copy(fixture_mp3(), &track_path).unwrap();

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
    let song_id = data_from_body(&songs_body)["items"][0]["id"]
        .as_i64()
        .unwrap();

    // 1. 通过 POST /api/library/songs/{id}/assets 保存逐字 .qrc 歌词与单曲同名封面到旁置 Sidecar
    let qrc_raw = "[1000,2500]星(1000,600)海(1600,900)";
    let save_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/library/songs/{song_id}/assets"))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "target": "sidecar",
                        "lyrics": qrc_raw,
                        "lyrics_format": "qrc",
                        "cover_base64": tiny_png_data_url(),
                        "cover_scope": "track"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(save_resp.status(), StatusCode::OK);
    let save_body = to_bytes(save_resp.into_body(), usize::MAX).await.unwrap();
    let save_data = data_from_body(&save_body);
    assert_eq!(save_data["storage_mode"], "sidecar");
    assert_eq!(save_data["lyrics_format"], "qrc");
    assert_eq!(save_data["cover_updated"], true);

    // 2. 验证 GET /api/library/songs/{id}/lyrics 完整返回 raw 逐字原文与格式
    let lyr_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/library/songs/{song_id}/lyrics"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(lyr_resp.status(), StatusCode::OK);
    let lyr_body = to_bytes(lyr_resp.into_body(), usize::MAX).await.unwrap();
    let lyr_data = data_from_body(&lyr_body);
    assert_eq!(lyr_data["lyrics_source_kind"], "sidecar");
    assert_eq!(lyr_data["lyrics_format"], "qrc");
    assert_eq!(lyr_data["raw"], qrc_raw);

    // 3. 验证 GET /api/library/sidecars/scan 预览发现旁置歌词与封面
    let preview_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/library/sidecars/scan")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(preview_resp.status(), StatusCode::OK);
    let preview_body = to_bytes(preview_resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let preview_data = data_from_body(&preview_body);
    assert_eq!(preview_data["candidate_count"], 1);
    assert_eq!(preview_data["lyrics_sidecar_count"], 1);
    assert_eq!(preview_data["cover_sidecar_count"], 1);

    // 4. 验证 POST /api/library/sidecars/pack 一键原子打包内嵌进音频本体
    let pack_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/library/sidecars/pack")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "song_ids": [song_id],
                        "pack_lyrics": true,
                        "pack_cover": true,
                        "overwrite_embedded": true,
                        "after_pack": "keep"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(pack_resp.status(), StatusCode::OK);
    let pack_body = to_bytes(pack_resp.into_body(), usize::MAX).await.unwrap();
    let pack_data = data_from_body(&pack_body);
    assert_eq!(pack_data["packed_songs"], 1);
    assert_eq!(pack_data["embedded_lyrics_count"], 1);
    assert_eq!(pack_data["embedded_cover_count"], 1);
}
