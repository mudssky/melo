use std::path::PathBuf;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use base64::Engine as _;
use tower::ServiceExt;

fn fixture_mp3() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/full_test.mp3")
}

fn tiny_png_data_url() -> String {
    let img = image::RgbaImage::from_pixel(2, 2, image::Rgba([40, 180, 120, 255]));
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
async fn playlist_cover_blob_etag_storage_overview_and_gc_api() {
    let harness = melo::test_support::TestHarness::new().await;
    let music_dir = harness.root.path().join("music");
    std::fs::create_dir_all(&music_dir).unwrap();
    let track_path = music_dir.join("Ocean.mp3");
    std::fs::copy(fixture_mp3(), &track_path).unwrap();

    let app = melo::daemon::app::test_router_with_settings(harness.settings.clone()).await;

    // 1. 创建歌单并上传自定义封面到 BlobStore
    let create_pl = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/playlists")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"name":"夏日歌单"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_pl.status(), StatusCode::OK);

    let put_cover = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/playlists/%E5%A4%8F%E6%97%A5%E6%AD%8C%E5%8D%95/cover")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({ "cover_base64": tiny_png_data_url() }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(put_cover.status(), StatusCode::OK);
    let put_body = to_bytes(put_cover.into_body(), usize::MAX).await.unwrap();
    let sha = data_from_body(&put_body)["cover_blob_sha256"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(sha.len(), 64);

    // 2. 读取歌单封面验证强 ETag 与 304 Not Modified
    let get_cover = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/playlists/%E5%A4%8F%E6%97%A5%E6%AD%8C%E5%8D%95/cover")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(get_cover.status(), StatusCode::OK);
    let etag = get_cover
        .headers()
        .get(header::ETAG)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert_eq!(etag, format!("\"{sha}\""));

    let get_304 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/playlists/%E5%A4%8F%E6%97%A5%E6%AD%8C%E5%8D%95/cover")
                .header(header::IF_NONE_MATCH, &etag)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(get_304.status(), StatusCode::NOT_MODIFIED);

    // 3. 验证 /api/storage/overview 准确汇总 Blob 占用，移除封面后 /api/storage/blobs/gc 回收孤儿
    let ov_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/storage/overview")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ov_resp.status(), StatusCode::OK);
    let ov_data = data_from_body(&to_bytes(ov_resp.into_body(), usize::MAX).await.unwrap());
    assert_eq!(ov_data["total_blobs"], 1);
    assert_eq!(ov_data["orphan_blobs"], 0);

    let del_cover = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri("/api/playlists/%E5%A4%8F%E6%97%A5%E6%AD%8C%E5%8D%95/cover")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_cover.status(), StatusCode::OK);

    let gc_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/storage/blobs/gc")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(gc_resp.status(), StatusCode::OK);
    let gc_data = data_from_body(&to_bytes(gc_resp.into_body(), usize::MAX).await.unwrap());
    assert_eq!(gc_data["deleted_blobs"], 1);
    assert_eq!(gc_data["remaining_blobs"], 0);

    // 4. 扫描歌曲并验证 /api/library/songs/{id}/lyrics 的 ETag + 304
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
    let song_id = data_from_body(&to_bytes(songs_resp.into_body(), usize::MAX).await.unwrap())
        ["items"][0]["id"]
        .as_i64()
        .unwrap();

    let lyr_1 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/library/songs/{song_id}/lyrics"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(lyr_1.status(), StatusCode::OK);
    let lyr_etag = lyr_1
        .headers()
        .get(header::ETAG)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();

    let lyr_304 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/library/songs/{song_id}/lyrics"))
                .header(header::IF_NONE_MATCH, lyr_etag)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(lyr_304.status(), StatusCode::NOT_MODIFIED);
}
