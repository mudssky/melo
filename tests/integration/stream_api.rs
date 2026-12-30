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

#[tokio::test]
async fn stream_rejects_invalid_quality_and_exposes_config_capability() {
    let (_harness, app, song_id) = scan_song_fixture(b"0123456789").await;

    let bad = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/library/songs/{song_id}/stream?quality=lossy"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad.status(), StatusCode::BAD_REQUEST);

    let cfg_resp = app
        .oneshot(
            Request::builder()
                .uri("/api/system/config")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cfg_resp.status(), StatusCode::OK);
    let cfg_body = to_bytes(cfg_resp.into_body(), usize::MAX).await.unwrap();
    let cfg = data_from_body(&cfg_body);
    assert!(cfg["stream"]["transcode_available"].is_boolean());
    assert_eq!(
        cfg["stream"]["supported_qualities"],
        serde_json::json!(["original", "high", "balanced", "saver"])
    );
}

#[tokio::test]
async fn stream_falls_back_to_original_and_supports_etag_304_when_disabled() {
    let mut harness = melo::test_support::TestHarness::new().await;
    harness.settings.stream.transcode_enabled = false;
    let music_dir = harness.root.path().join("music");
    std::fs::create_dir_all(&music_dir).unwrap();
    let payload = b"raw-flac-placeholder-bytes";
    std::fs::write(music_dir.join("fallback.flac"), payload).unwrap();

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

    let list_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/library/songs?limit=10&offset=0")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let list_body = to_bytes(list_resp.into_body(), usize::MAX).await.unwrap();
    let song_id = data_from_body(&list_body)["items"][0]["id"]
        .as_i64()
        .unwrap();

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/library/songs/{song_id}/stream?quality=balanced"
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        resp.headers().get("x-melo-stream-mode").unwrap(),
        "fallback-original"
    );
    assert_eq!(
        resp.headers().get("x-melo-stream-quality").unwrap(),
        "original"
    );
    let etag = resp
        .headers()
        .get(header::ETAG)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    let body = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
    assert_eq!(body.as_ref(), payload);

    // 携带匹配 ETag 命中 304 Not Modified
    let not_modified = app
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/library/songs/{song_id}/stream?quality=balanced"
                ))
                .header(header::IF_NONE_MATCH, etag)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(not_modified.status(), StatusCode::NOT_MODIFIED);
}

#[tokio::test]
async fn stream_transcodes_real_flac_with_cache_range_and_304() {
    let ffmpeg_ok = std::process::Command::new("ffmpeg")
        .arg("-version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !ffmpeg_ok {
        return;
    }

    let harness = melo::test_support::TestHarness::new().await;
    let music_dir = harness.root.path().join("music");
    std::fs::create_dir_all(&music_dir).unwrap();
    let flac_path = music_dir.join("tone.flac");
    let gen_status = std::process::Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=1",
        ])
        .arg(&flac_path)
        .status()
        .expect("run ffmpeg to generate temporary flac fixture");
    assert!(gen_status.success());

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

    let list_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/library/songs?limit=10&offset=0")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let list_body = to_bytes(list_resp.into_body(), usize::MAX).await.unwrap();
    let song_id = data_from_body(&list_body)["items"][0]["id"]
        .as_i64()
        .unwrap();

    // 1. 首次请求 balanced（默认自动择优 opus/mp3/m4a）：验证实时流式或落盘交付 + Server-Timing
    let first = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/library/songs/{song_id}/stream?quality=balanced"
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(first.status(), StatusCode::OK);
    let content_type = first
        .headers()
        .get(header::CONTENT_TYPE)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(
        matches!(
            content_type.as_str(),
            "audio/ogg" | "audio/mpeg" | "audio/mp4"
        ),
        "unexpected content-type={content_type}"
    );
    let mode = first
        .headers()
        .get("x-melo-stream-mode")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(
        matches!(mode.as_str(), "transcoded-live" | "transcoded"),
        "unexpected mode={mode}"
    );
    assert_eq!(
        first.headers().get("x-melo-stream-quality").unwrap(),
        "balanced"
    );
    assert!(first.headers().get("server-timing").is_some());
    assert!(first.headers().get("x-melo-stream-format").is_some());
    let first_bytes = to_bytes(first.into_body(), usize::MAX).await.unwrap();
    assert!(first_bytes.len() > 64);

    // 等待后台 Tee 原子落盘完成，随后二次请求应命中磁盘缓存并返回 206 Partial Content 与 ETag
    tokio::time::sleep(std::time::Duration::from_millis(80)).await;
    let ranged = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/library/songs/{song_id}/stream?quality=balanced"
                ))
                .header(header::RANGE, "bytes=0-31")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ranged.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        ranged.headers().get("x-melo-stream-mode").unwrap(),
        "transcoded-cache"
    );
    let etag = ranged
        .headers()
        .get(header::ETAG)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    let ranged_bytes = to_bytes(ranged.into_body(), usize::MAX).await.unwrap();
    assert_eq!(ranged_bytes.as_ref(), &first_bytes[..32]);

    // 3. ETag 条件请求：返回 304 Not Modified
    let cached_304 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/library/songs/{song_id}/stream?quality=balanced"
                ))
                .header(header::IF_NONE_MATCH, etag)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cached_304.status(), StatusCode::NOT_MODIFIED);

    // 4. offset Seek 流式管道请求与非法参数校验
    let seek_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/library/songs/{song_id}/stream?quality=balanced&offset=0.2"
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(seek_resp.status(), StatusCode::OK);
    assert_eq!(
        seek_resp.headers().get("x-melo-stream-mode").unwrap(),
        "transcoded-seek"
    );
    assert!(seek_resp.headers().get("x-melo-stream-offset").is_some());
    let seek_bytes = to_bytes(seek_resp.into_body(), usize::MAX).await.unwrap();
    assert!(seek_bytes.len() > 32);

    let bad_offset = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/library/songs/{song_id}/stream?quality=balanced&offset=-1"
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_offset.status(), StatusCode::BAD_REQUEST);

    let bad_format = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/library/songs/{song_id}/stream?quality=balanced&format=wma"
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_format.status(), StatusCode::BAD_REQUEST);

    // 5. 后台预热接口：已缓存档位返回 ready (200)，未缓存档位返回 queued/in_flight (202)
    let prewarm_ready = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/api/library/songs/{song_id}/stream/prewarm?quality=balanced"
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(prewarm_ready.status(), StatusCode::OK);
    let prewarm_ready_data = data_from_body(
        &to_bytes(prewarm_ready.into_body(), usize::MAX)
            .await
            .unwrap(),
    );
    assert_eq!(prewarm_ready_data["status"], "ready");

    let prewarm_queued = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/api/library/songs/{song_id}/stream/prewarm?quality=saver"
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(prewarm_queued.status(), StatusCode::ACCEPTED);
    let prewarm_queued_data = data_from_body(
        &to_bytes(prewarm_queued.into_body(), usize::MAX)
            .await
            .unwrap(),
    );
    assert!(matches!(
        prewarm_queued_data["status"].as_str(),
        Some("queued" | "in_flight")
    ));
}

#[tokio::test]
async fn stream_enables_browser_cache_only_when_version_matches_source_mtime() {
    let payload = b"0123456789abcdefCACHE_CONTROL_TEST";
    let (harness, app, song_id) = scan_song_fixture(payload).await;
    let song_path = harness.root.path().join("music/stream-demo.mp3");
    let mtime = std::fs::metadata(&song_path)
        .unwrap()
        .modified()
        .unwrap()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    assert!(mtime > 0);

    // 1. 不带版本参数 v 时保持协商缓存（max-age=0）
    let unversioned = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/library/songs/{song_id}/stream"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unversioned.status(), StatusCode::OK);
    assert_eq!(
        unversioned.headers().get(header::CACHE_CONTROL).unwrap(),
        "private, max-age=0, no-transform"
    );

    // 2. 携带与源音频 mtime 匹配的版本指纹 v 时放宽为 7 天私有缓存（支持 200 与 206 Range）
    let versioned_full = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/library/songs/{song_id}/stream?v={mtime}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(versioned_full.status(), StatusCode::OK);
    assert_eq!(
        versioned_full.headers().get(header::CACHE_CONTROL).unwrap(),
        "private, max-age=604800, no-transform"
    );

    let versioned_range = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/library/songs/{song_id}/stream?v={mtime}"))
                .header(header::RANGE, "bytes=0-9")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(versioned_range.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        versioned_range
            .headers()
            .get(header::CACHE_CONTROL)
            .unwrap(),
        "private, max-age=604800, no-transform"
    );

    // 3. 携带过期的版本指纹 v 时退回 max-age=0，避免旧 URL 污染浏览器磁盘缓存
    let stale_version = mtime.saturating_sub(1);
    let stale_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/library/songs/{song_id}/stream?v={stale_version}"
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(stale_resp.status(), StatusCode::OK);
    assert_eq!(
        stale_resp.headers().get(header::CACHE_CONTROL).unwrap(),
        "private, max-age=0, no-transform"
    );

    // 4. 音频流携带 no-transform，即使客户端声明 Accept-Encoding: br, gzip 也绝不被二次压缩
    let audio_no_compress = app
        .oneshot(
            Request::builder()
                .uri(format!("/api/library/songs/{song_id}/stream?v={mtime}"))
                .header(header::ACCEPT_ENCODING, "br, gzip")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(audio_no_compress.status(), StatusCode::OK);
    assert!(
        audio_no_compress
            .headers()
            .get(header::CONTENT_ENCODING)
            .is_none()
    );
    assert_eq!(
        audio_no_compress
            .headers()
            .get(header::CONTENT_LENGTH)
            .unwrap()
            .to_str()
            .unwrap(),
        payload.len().to_string()
    );
}
