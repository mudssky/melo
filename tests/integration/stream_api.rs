use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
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

/// 扫描样例曲库，返回 harness（保活临时目录）与 app、song_id。
///
/// # 参数
/// - `payload`：写入音频文件的字节
///
/// # 返回值
/// - `(TestHarness, Router, i64)`：临时环境、路由、歌曲 ID
async fn scan_song_fixture(payload: &[u8]) -> (melo::test_support::TestHarness, axum::Router, i64) {
    let harness = melo::test_support::TestHarness::new().await;
    let music_dir = harness.root.path().join("music");
    std::fs::create_dir_all(&music_dir).unwrap();
    let song_path = music_dir.join("stream-demo.mp3");
    std::fs::write(&song_path, payload).unwrap();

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
    let song_id = list_data["items"][0]["id"].as_i64().unwrap();

    (harness, app, song_id)
}

#[tokio::test]
async fn stream_returns_full_body_with_accept_ranges() {
    let payload = b"0123456789abcdefSTREAM";
    let (_harness, app, song_id) = scan_song_fixture(payload).await;

    let response = app
        .oneshot(
            Request::builder()
                .uri(format!("/api/library/songs/{song_id}/stream"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    let status = response.status();
    let headers = response.headers().clone();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    assert_eq!(
        status,
        StatusCode::OK,
        "status={status} headers={headers:?} body={}",
        String::from_utf8_lossy(&body)
    );
    assert_eq!(headers.get(header::ACCEPT_RANGES).unwrap(), "bytes");
    assert_eq!(
        headers
            .get(header::CONTENT_LENGTH)
            .unwrap()
            .to_str()
            .unwrap(),
        payload.len().to_string()
    );
    let content_type = headers.get(header::CONTENT_TYPE).unwrap().to_str().unwrap();
    assert!(
        content_type.contains("audio")
            || content_type.contains("mpeg")
            || content_type == "application/octet-stream",
        "content_type={content_type}"
    );
    assert_eq!(body.as_ref(), payload);
}

#[tokio::test]
async fn stream_supports_byte_range() {
    let payload = b"0123456789";
    let (_harness, app, song_id) = scan_song_fixture(payload).await;

    let response = app
        .oneshot(
            Request::builder()
                .uri(format!("/api/library/songs/{song_id}/stream"))
                .header(header::RANGE, "bytes=2-5")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    let status = response.status();
    let headers = response.headers().clone();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    assert_eq!(
        status,
        StatusCode::PARTIAL_CONTENT,
        "status={status} body={}",
        String::from_utf8_lossy(&body)
    );
    assert_eq!(
        headers
            .get(header::CONTENT_RANGE)
            .unwrap()
            .to_str()
            .unwrap(),
        "bytes 2-5/10"
    );
    assert_eq!(
        headers
            .get(header::CONTENT_LENGTH)
            .unwrap()
            .to_str()
            .unwrap(),
        "4"
    );
    assert_eq!(body.as_ref(), b"2345");
}

#[tokio::test]
async fn stream_rejects_unsatisfiable_range() {
    let payload = b"0123456789";
    let (_harness, app, song_id) = scan_song_fixture(payload).await;

    let response = app
        .oneshot(
            Request::builder()
                .uri(format!("/api/library/songs/{song_id}/stream"))
                .header(header::RANGE, "bytes=99-120")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    let status = response.status();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    assert_eq!(
        status,
        StatusCode::RANGE_NOT_SATISFIABLE,
        "status={status} body={}",
        String::from_utf8_lossy(&body)
    );
}

#[tokio::test]
async fn stream_missing_song_returns_404() {
    let harness = melo::test_support::TestHarness::new().await;
    let app = melo::daemon::app::test_router_with_settings(harness.settings.clone()).await;

    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/library/songs/999999/stream")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn stream_rejects_path_traversal_in_stored_path() {
    let err =
        melo::api::library_stream::resolve_safe_audio_path("/music/../../etc/passwd").unwrap_err();
    assert_eq!(err.status, StatusCode::FORBIDDEN);
    assert_eq!(err.code, 1403);
    assert_eq!(err.msg, "stream_path_traversal");
}

#[cfg(unix)]
#[tokio::test]
async fn stream_refuses_replaced_symlink() {
    let (harness, app, id) = scan_song_fixture(b"fixture").await;
    let song = harness.root.path().join("music/stream-demo.mp3");
    let other = harness.root.path().join("other.txt");
    std::fs::write(&other, b"unrelated").unwrap();
    std::fs::remove_file(&song).unwrap();
    std::os::unix::fs::symlink(other, song).unwrap();
    let response = app
        .oneshot(
            Request::builder()
                .uri(format!("/api/library/songs/{id}/stream"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}
