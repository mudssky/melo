use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use melo::daemon::app::test_router;
use tower::ServiceExt;
fn queue_item(id: i64, title: &str) -> serde_json::Value {
    serde_json::json!({
        "song_id": id,
        "path": format!("/tmp/{title}.flac"),
        "title": title,
        "duration_seconds": 120.0
    })
}

async fn post_json(
    app: &axum::Router,
    uri: &str,
    body: serde_json::Value,
    headers: &[(&str, &str)],
) -> (StatusCode, serde_json::Value) {
    let mut builder = Request::builder().method("POST").uri(uri);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let response = app
        .clone()
        .oneshot(
            builder
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or(serde_json::json!({}));
    (status, json)
}

async fn get_status(
    app: &axum::Router,
    headers: &[(&str, &str)],
) -> (StatusCode, serde_json::Value) {
    let mut builder = Request::builder().method("GET").uri("/api/player/status");
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let response = app
        .clone()
        .oneshot(builder.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    (status, json)
}

#[tokio::test]
async fn dual_clients_isolate_queues_and_do_not_write_global() {
    let app = test_router().await;

    // client A / B 各自入队并 select
    let (status, _) = post_json(
        &app,
        "/api/queue/add",
        serde_json::json!({ "items": [queue_item(1, "A1"), queue_item(2, "A2")] }),
        &[
            ("x-melo-client-id", "client-a"),
            ("x-melo-playback-target", "client"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = post_json(
        &app,
        "/api/queue/select",
        serde_json::json!({ "index": 1 }),
        &[("x-melo-client-id", "client-a")],
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = post_json(
        &app,
        "/api/queue/add",
        serde_json::json!({ "items": [queue_item(9, "B1")] }),
        &[("x-melo-client-id", "client-b")],
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, snap_a) = get_status(&app, &[("x-melo-client-id", "client-a")]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(snap_a["data"]["queue_len"], 2);
    assert_eq!(snap_a["data"]["queue_index"], 1);
    assert_eq!(snap_a["data"]["current_song"]["song_id"], 2);
    assert_eq!(snap_a["data"]["playback_state"], "paused");
    assert_eq!(snap_a["data"]["backend_name"], "client");

    let (status, snap_b) = get_status(&app, &[("x-melo-client-id", "client-b")]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(snap_b["data"]["queue_len"], 1);
    assert_eq!(snap_b["data"]["queue_preview"][0], "B1");

    // 全局队列（无 client 头）应仍为空：client 路径零写入 PlayerService
    let (status, global) = get_status(&app, &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(global["data"]["queue_len"], 0);
    assert!(global["data"]["current_song"].is_null());
}

#[tokio::test]
async fn legacy_without_client_header_still_writes_global_queue() {
    let app = test_router().await;
    let (status, snap) = post_json(
        &app,
        "/api/queue/add",
        serde_json::json!({ "items": [queue_item(3, "G1")] }),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(snap["data"]["queue_len"], 1);
    assert_eq!(snap["data"]["queue_preview"][0], "G1");
}
#[tokio::test]
async fn client_scope_rejects_server_output_controls() {
    let app = test_router().await;
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/player/play")
                .header("x-melo-client-id", "client-a")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(json["code"], 1409);
    assert_eq!(json["msg"], "client_scope_no_server_output");
}

#[tokio::test]
async fn explicit_server_target_uses_global_even_with_client_id() {
    let app = test_router().await;
    let (status, snap) = post_json(
        &app,
        "/api/queue/add",
        serde_json::json!({ "items": [queue_item(5, "ServerTrack")] }),
        &[
            ("x-melo-client-id", "client-a"),
            ("x-melo-playback-target", "server"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(snap["data"]["queue_len"], 1);

    // client 域仍空
    let (status, client_snap) = get_status(&app, &[("x-melo-client-id", "client-a")]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(client_snap["data"]["queue_len"], 0);
}
