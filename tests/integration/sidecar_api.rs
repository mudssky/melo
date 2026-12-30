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

#[tokio::test]
async fn song_edit_policy_metadata_overlay_and_independent_asset_strategies_api() {
    let harness = melo::test_support::TestHarness::new().await;
    let music_dir = harness.root.path().join("music");
    std::fs::create_dir_all(&music_dir).unwrap();
    let track_path = music_dir.join("Orbit.mp3");
    std::fs::copy(fixture_mp3(), &track_path).unwrap();
    let original_bytes = std::fs::read(&track_path).unwrap();

    let app = melo::daemon::app::test_router_with_settings(harness.settings.clone()).await;

    // 1. 扫描入库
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
    let song_id =
        data_from_body(&to_bytes(songs_resp.into_body(), usize::MAX).await.unwrap())["items"][0]
            ["id"]
            .as_i64()
            .unwrap();

    // 2. 验证 GET/PUT /api/library/edit-policy 默认值与持久化更新
    let get_policy = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/library/edit-policy")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(get_policy.status(), StatusCode::OK);
    let default_policy =
        data_from_body(&to_bytes(get_policy.into_body(), usize::MAX).await.unwrap());
    assert_eq!(default_policy["metadata_save_strategy"], "overlay");
    assert_eq!(default_policy["cover_save_strategy"], "sidecar");
    assert_eq!(default_policy["lyrics_save_strategy"], "sidecar");

    let put_policy = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/library/edit-policy")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "metadata_save_strategy": "overlay",
                        "cover_save_strategy": "follow",
                        "lyrics_save_strategy": "sidecar"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(put_policy.status(), StatusCode::OK);
    let updated_policy =
        data_from_body(&to_bytes(put_policy.into_body(), usize::MAX).await.unwrap());
    assert_eq!(updated_policy["cover_save_strategy"], "follow");

    // 3. 基础元数据默认写入 SQLite 本地覆盖层：零修改原音频、不改路径，详情页可读出全部字段
    let tag_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/library/songs/{song_id}/tags"))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "title": "Orbit Overlay Title",
                        "artist": "Melo Synth",
                        "album": "Zero Touch",
                        "genre": "Electronic"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(tag_resp.status(), StatusCode::OK);
    let tag_data = data_from_body(&to_bytes(tag_resp.into_body(), usize::MAX).await.unwrap());
    assert_eq!(tag_data["storage_mode"], "overlay");
    assert_eq!(tag_data["title"], "Orbit Overlay Title");
    assert_eq!(std::fs::read(&track_path).unwrap(), original_bytes);

    let detail_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/library/songs/{song_id}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let detail_data = data_from_body(&to_bytes(detail_resp.into_body(), usize::MAX).await.unwrap());
    assert_eq!(detail_data["title"], "Orbit Overlay Title");
    assert_eq!(detail_data["artist"], "Melo Synth");
    assert_eq!(detail_data["album"], "Zero Touch");
    assert_eq!(detail_data["genre"], "Electronic");
    assert_eq!(detail_data["has_metadata_overlay"], true);
    assert_eq!(detail_data["metadata_source_kind"], "overlay");

    // 4. 预览待写回覆盖层（dry_run）再正式写回原音频
    let dry_wb = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/storage/overlays/writeback")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"dry_run":true}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dry_wb.status(), StatusCode::OK);
    let dry_data = data_from_body(&to_bytes(dry_wb.into_body(), usize::MAX).await.unwrap());
    assert_eq!(dry_data["dry_run"], true);
    assert_eq!(dry_data["written_songs"], 1);
    assert_eq!(dry_data["items"][0]["wrote_metadata"], true);
    assert_eq!(std::fs::read(&track_path).unwrap(), original_bytes);

    let real_wb = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/storage/overlays/writeback")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"dry_run":false}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(real_wb.status(), StatusCode::OK);
    let real_data = data_from_body(&to_bytes(real_wb.into_body(), usize::MAX).await.unwrap());
    assert_eq!(real_data["written_songs"], 1);
    assert_eq!(real_data["items"][0]["wrote_metadata"], true);

    // 5. 封面与歌词各自独立保存策略（封面 embedded，歌词 sidecar）+ sidecar pack dry_run
    let assets_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/library/songs/{song_id}/assets"))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "cover_target": "embedded",
                        "lyrics_target": "sidecar",
                        "lyrics": "[00:01.00]独立策略外置歌词",
                        "lyrics_format": "lrc",
                        "cover_base64": tiny_png_data_url()
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(assets_resp.status(), StatusCode::OK);
    let assets_data = data_from_body(&to_bytes(assets_resp.into_body(), usize::MAX).await.unwrap());
    assert_eq!(assets_data["storage_mode"], "mixed");
    assert_eq!(assets_data["cover_storage_mode"], "embedded");
    assert_eq!(assets_data["lyrics_storage_mode"], "sidecar");

    let dry_pack = app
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
                        "pack_cover": false,
                        "overwrite_embedded": true,
                        "after_pack": "keep",
                        "dry_run": true
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dry_pack.status(), StatusCode::OK);
    let dry_pack_data = data_from_body(&to_bytes(dry_pack.into_body(), usize::MAX).await.unwrap());
    assert_eq!(dry_pack_data["dry_run"], true);
    assert_eq!(dry_pack_data["packed_songs"], 1);
}
