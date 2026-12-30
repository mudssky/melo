use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use tower::ServiceExt;

fn data_from_body(body: &[u8]) -> serde_json::Value {
    let envelope: serde_json::Value = serde_json::from_slice(body).expect("响应必须是 JSON");
    assert_eq!(envelope["code"], 0, "envelope={envelope}");
    envelope["data"].clone()
}

fn minimal_woff2_bytes() -> Vec<u8> {
    let mut bytes = b"wOF2".to_vec();
    bytes.extend_from_slice(&[0u8; 44]);
    bytes
}

#[tokio::test]
async fn custom_fonts_upload_etag_gc_protection_and_delete_api() {
    let harness = melo::test_support::TestHarness::new().await;
    let app = melo::daemon::app::test_router_with_settings(harness.settings.clone()).await;

    // 1. 初始列表返回空自定义字体 + 内置精选 OFL 开源目录
    let list_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/fonts")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(list_resp.status(), StatusCode::OK);
    let list_body = to_bytes(list_resp.into_body(), usize::MAX).await.unwrap();
    let list_data = data_from_body(&list_body);
    assert_eq!(list_data["fonts"].as_array().unwrap().len(), 0);
    assert!(!list_data["catalog"].as_array().unwrap().is_empty());

    // 2. 上传非法字节被拒绝（400）
    let bad_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/fonts?name=BadFont&filename=bad.woff2")
                .header(header::CONTENT_TYPE, "application/octet-stream")
                .body(Body::from(b"not-a-font-payload".to_vec()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_resp.status(), StatusCode::BAD_REQUEST);

    // 3. 上传合法 WOFF2 字体成功
    let payload = minimal_woff2_bytes();
    let upload_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/fonts?name=%E9%9C%9E%E9%B9%9C%E6%B5%8B%E8%AF%95&filename=demo.woff2")
                .header(header::CONTENT_TYPE, "application/octet-stream")
                .body(Body::from(payload.clone()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(upload_resp.status(), StatusCode::OK);
    let upload_body = to_bytes(upload_resp.into_body(), usize::MAX).await.unwrap();
    let font_data = data_from_body(&upload_body);
    let font_id = font_data["id"].as_i64().unwrap();
    assert_eq!(font_data["name"].as_str().unwrap(), "霞鹜测试");
    assert_eq!(font_data["format"].as_str().unwrap(), "woff2");
    assert!(
        font_data["family"]
            .as_str()
            .unwrap()
            .starts_with("MeloCustomFont-")
    );

    // 4. 下载字体文件校验 Content-Type / 强 ETag / 304 Not Modified
    let file_uri = format!("/api/fonts/{font_id}/file");
    let get_file = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(&file_uri)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(get_file.status(), StatusCode::OK);
    assert_eq!(
        get_file
            .headers()
            .get(header::CONTENT_TYPE)
            .unwrap()
            .to_str()
            .unwrap(),
        "font/woff2"
    );
    let etag = get_file
        .headers()
        .get(header::ETAG)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    let returned_bytes = to_bytes(get_file.into_body(), usize::MAX).await.unwrap();
    assert_eq!(returned_bytes.as_ref(), payload.as_slice());

    let get_304 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(&file_uri)
                .header(header::IF_NONE_MATCH, &etag)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(get_304.status(), StatusCode::NOT_MODIFIED);

    // 5. 触发存储 GC，被引用的自定义字体 Blob 不可被误删
    let gc_before = app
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
    assert_eq!(gc_before.status(), StatusCode::OK);
    let gc_before_body = to_bytes(gc_before.into_body(), usize::MAX).await.unwrap();
    assert_eq!(data_from_body(&gc_before_body)["deleted_blobs"], 0);

    // 6. 删除字体后，读取文件返回 404，随后 GC 正确清理孤儿字体 Blob
    let del_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/fonts/{font_id}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_resp.status(), StatusCode::OK);

    let after_del = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(&file_uri)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(after_del.status(), StatusCode::NOT_FOUND);

    let gc_after = app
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
    assert_eq!(gc_after.status(), StatusCode::OK);
    let gc_after_body = to_bytes(gc_after.into_body(), usize::MAX).await.unwrap();
    assert_eq!(data_from_body(&gc_after_body)["deleted_blobs"], 1);
}

#[tokio::test]
async fn user_preferences_cross_device_sync_api() {
    let harness = melo::test_support::TestHarness::new().await;
    let app = melo::daemon::app::test_router_with_settings(harness.settings.clone()).await;

    // 1. 首次读取不存在的命名空间返回 preference=null
    let initial = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/user/preferences/player_skin")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(initial.status(), StatusCode::OK);
    let initial_body = to_bytes(initial.into_body(), usize::MAX).await.unwrap();
    assert!(data_from_body(&initial_body)["preference"].is_null());

    // 2. 写入外观偏好并回读验证
    let payload = serde_json::json!({
        "payload": {
            "skinId": "lyric-cinema",
            "globalLyricsFont": { "family": "LXGW WenKai", "label": "霞鹜文楷", "customFontId": null },
            "globalLyricsFontWeight": 600,
            "globalLyricsFontSize": 20
        }
    });
    let put_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/user/preferences/player_skin")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(put_resp.status(), StatusCode::OK);

    let get_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/user/preferences/player_skin")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(get_resp.status(), StatusCode::OK);
    let get_body = to_bytes(get_resp.into_body(), usize::MAX).await.unwrap();
    let pref = &data_from_body(&get_body)["preference"];
    assert_eq!(pref["namespace"], "player_skin");
    assert_eq!(pref["payload"]["skinId"], "lyric-cinema");
    assert_eq!(pref["payload"]["globalLyricsFontWeight"], 600);
    assert_eq!(pref["payload"]["globalLyricsFontSize"], 20);

    // 3. 非法命名空间返回 400
    let invalid_ns = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/user/preferences/bad$ns")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(invalid_ns.status(), StatusCode::BAD_REQUEST);
}
