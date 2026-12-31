use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use serde_json::{Value, json};
use tower::ServiceExt;

use melo::core::config::settings::Settings;
use melo::daemon::app::AppState;
use melo::daemon::server::router;
use melo::domain::library::scanner::ScanOptions;

fn unwrap_data(body: &[u8]) -> Value {
    let env: Value = serde_json::from_slice(body).expect("JSON envelope");
    assert_eq!(env["code"], 0, "envelope={env}");
    env["data"].clone()
}

#[tokio::test]
async fn download_submit_validates_target_enqueues_jobloom_and_serves_danmaku_and_mv_range() {
    let tmp = tempfile::tempdir().unwrap();
    let lib_dir = tmp.path().join("Music");
    std::fs::create_dir_all(&lib_dir).unwrap();

    let audio_file = lib_dir.join("DemoTrack.m4a");
    let dm_file = lib_dir.join("DemoTrack.danmaku.xml");
    let mv_file = lib_dir.join("DemoTrack.mv.mp4");
    std::fs::write(&audio_file, b"fake-audio").unwrap();
    std::fs::write(
        &dm_file,
        r#"<?xml version="1.0" encoding="UTF-8"?><i>
            <d p="2.5,1,25,16777215,1700000000,0,u1,1">前排打卡</d>
            <d p="8.0,5,25,16711680,1700000000,0,u2,2">高能！</d>
        </i>"#,
    )
    .unwrap();
    std::fs::write(&mv_file, b"0123456789ABCDEF").unwrap();

    let settings = Settings::for_test(tmp.path().join("melo.db"));
    let state = AppState::for_test_with_settings(settings).await;
    let app = router(state.clone());

    let root = state
        .library
        .repository()
        .upsert_library_root(&lib_dir.to_string_lossy(), Some("主库"), false, true, false)
        .await
        .unwrap();
    state
        .scan_manager
        .run_scan_and_wait(
            state.library.clone(),
            None,
            vec![lib_dir.clone()],
            ScanOptions::default(),
        )
        .await
        .unwrap();

    let songs = state.library.repository().list_songs().await.unwrap();
    assert_eq!(songs.len(), 1);
    let song_id = songs[0].id;

    // 1. 弹幕与 MV 状态接口
    let dm_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/library/songs/{song_id}/danmaku"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dm_resp.status(), StatusCode::OK);
    let dm = unwrap_data(&to_bytes(dm_resp.into_body(), usize::MAX).await.unwrap());
    assert_eq!(dm["has_danmaku"], true);
    assert_eq!(dm["has_mv"], true);
    assert_eq!(dm["total"], 2);
    assert_eq!(dm["items"][0]["text"], "前排打卡");

    // 2. MV 伴随视频 Range 206 流式返回
    let mv_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/library/songs/{song_id}/mv"))
                .header(header::RANGE, "bytes=4-9")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(mv_resp.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        mv_resp
            .headers()
            .get(header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok()),
        Some("bytes 4-9/16")
    );
    let mv_bytes = to_bytes(mv_resp.into_body(), usize::MAX).await.unwrap();
    assert_eq!(mv_bytes.as_ref(), b"456789");

    // 3. 路径穿越 sub_dir 必须被拒绝
    let bad_sub = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/downloads/submit")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "source_platform": "bilibili",
                        "mode": "audio_only",
                        "root_id": root.id,
                        "sub_dir": "../escape",
                        "entries": [{ "url": "https://www.bilibili.com/video/BV1xx411c7mD", "title": "Bad" }]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_ne!(bad_sub.status(), StatusCode::OK);

    // 4. 多分 P 批量提交 -> 自动创建 JobLoom Batch Run 并持久化 2 条任务
    let submit_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/downloads/submit")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "source_platform": "bilibili",
                        "mode": "audio_with_mv",
                        "root_id": root.id,
                        "sub_dir": "OST/Anime",
                        "cover_frame_seconds": 12.5,
                        "save_danmaku": true,
                        "entries": [
                            { "url": "https://www.bilibili.com/video/BV1xx411c7mD?p=1", "title": "P1 翻唱", "uploader": "示例UP主" },
                            { "url": "https://www.bilibili.com/video/BV1xx411c7mD?p=2", "title": "P2 翻唱", "uploader": "示例UP主" }
                        ]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(submit_resp.status(), StatusCode::OK);
    let submitted = unwrap_data(&to_bytes(submit_resp.into_body(), usize::MAX).await.unwrap());
    assert!(submitted["run_id"].as_str().is_some());
    assert_eq!(submitted["tasks"].as_array().unwrap().len(), 2);

    let list_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/downloads/tasks")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(list_resp.status(), StatusCode::OK);
    let listed = unwrap_data(&to_bytes(list_resp.into_body(), usize::MAX).await.unwrap());
    assert_eq!(listed["items"].as_array().unwrap().len(), 2);

    // 5. 系统外部工具链探测 & 默认独立下载根与既有主曲库隔离
    let tools_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/system/tools")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(tools_resp.status(), StatusCode::OK);
    let tools = unwrap_data(&to_bytes(tools_resp.into_body(), usize::MAX).await.unwrap());
    assert_eq!(tools["ffmpeg"]["name"], "ffmpeg");
    assert_eq!(tools["ytdlp"]["name"], "yt-dlp");
    assert_eq!(tools["ytdlp"]["can_manage_update"], true);

    let status_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/downloads/status")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(status_resp.status(), StatusCode::OK);
    let dl_status = unwrap_data(&to_bytes(status_resp.into_body(), usize::MAX).await.unwrap());
    let default_root_id = dl_status["default_root_id"].as_i64().unwrap();
    assert_ne!(default_root_id, root.id);
    assert!(
        dl_status["default_download_dir"]
            .as_str()
            .unwrap()
            .ends_with("downloads")
    );

    // 6. 省略 root_id 提交时自动落入独立隔离下载根（绝不写入已有主库）
    let iso_submit = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/downloads/submit")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "source_platform": "youtube",
                        "mode": "audio_only",
                        "entries": [
                            { "url": "https://www.youtube.com/watch?v=dQw4w9WgXcQ", "title": "Isolated Track" }
                        ]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(iso_submit.status(), StatusCode::OK);
    let iso_data = unwrap_data(&to_bytes(iso_submit.into_body(), usize::MAX).await.unwrap());
    let iso_dir = iso_data["tasks"][0]["target_dir"].as_str().unwrap();
    assert!(iso_dir.ends_with("downloads"));
    assert!(!iso_dir.contains("Music"));
}
