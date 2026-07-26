use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use melo::core::config::settings::Settings;
use melo::daemon::app::test_router_with_settings;
use tower::ServiceExt;

async fn post(
    app: &axum::Router,
    uri: &str,
    body: Option<serde_json::Value>,
    headers: &[(&str, &str)],
) -> (StatusCode, serde_json::Value) {
    let mut builder = Request::builder().method("POST").uri(uri);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = if let Some(body) = body {
        builder
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    };
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json: serde_json::Value =
        serde_json::from_slice(&bytes).unwrap_or_else(|_| serde_json::json!({}));
    (status, json)
}

async fn get(
    app: &axum::Router,
    uri: &str,
    headers: &[(&str, &str)],
) -> (StatusCode, serde_json::Value) {
    let mut builder = Request::builder().method("GET").uri(uri);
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

fn settings_with_lock(ttl: u64, allow_steal: bool) -> Settings {
    let mut settings = Settings::for_test(
        std::env::temp_dir().join(format!("melo-output-lock-{}.db", uuid::Uuid::new_v4())),
    );
    settings.player.output_lock_ttl_secs = ttl;
    settings.player.output_allow_steal = allow_steal;
    settings
}

#[tokio::test]
async fn holder_blocks_other_client_play_with_1423() {
    let app = test_router_with_settings(settings_with_lock(30, true)).await;
    let (status, _) = post(
        &app,
        "/api/player/output/acquire",
        Some(serde_json::json!({"name": "Alice"})),
        &[("x-melo-client-id", "client-a")],
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/player/play")
                .header("x-melo-client-id", "client-b")
                .header("x-melo-playback-target", "server")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(json["code"], 1423);
    assert_eq!(json["msg"], "output_lock_held");
    assert_eq!(json["data"]["holder_client_id"], "client-a");
}

#[tokio::test]
async fn release_allows_other_client_to_acquire() {
    let app = test_router_with_settings(settings_with_lock(30, true)).await;
    post(
        &app,
        "/api/player/output/acquire",
        Some(serde_json::json!({})),
        &[("x-melo-client-id", "client-a")],
    )
    .await;
    let (status, _) = post(
        &app,
        "/api/player/output/release",
        None,
        &[("x-melo-client-id", "client-a")],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = post(
        &app,
        "/api/player/output/acquire",
        Some(serde_json::json!({})),
        &[("x-melo-client-id", "client-b")],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["data"]["holder_client_id"], "client-b");
}

#[tokio::test]
async fn steal_forbidden_when_disabled() {
    let app = test_router_with_settings(settings_with_lock(30, false)).await;
    post(
        &app,
        "/api/player/output/acquire",
        Some(serde_json::json!({})),
        &[("x-melo-client-id", "client-a")],
    )
    .await;
    let (status, body) = post(
        &app,
        "/api/player/output/steal",
        Some(serde_json::json!({})),
        &[("x-melo-client-id", "client-b")],
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], 1424);
}

#[tokio::test]
async fn local_client_scope_does_not_require_output_lock() {
    let app = test_router_with_settings(settings_with_lock(30, true)).await;
    // A 持锁
    post(
        &app,
        "/api/player/output/acquire",
        Some(serde_json::json!({})),
        &[("x-melo-client-id", "controller")],
    )
    .await;
    // B local 域仍可改私人队列（不检查 output lock）
    let (status, body) = post(
        &app,
        "/api/queue/add",
        Some(serde_json::json!({
            "items": [{
                "song_id": 1,
                "path": "/tmp/x.flac",
                "title": "local",
                "duration_seconds": 1.0
            }]
        })),
        &[("x-melo-client-id", "browser-b")],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["data"]["queue_len"], 1);
    assert_eq!(body["data"]["backend_name"], "client");
}

#[tokio::test]
async fn legacy_without_client_id_skips_lock_check() {
    let app = test_router_with_settings(settings_with_lock(30, true)).await;
    post(
        &app,
        "/api/player/output/acquire",
        Some(serde_json::json!({})),
        &[("x-melo-client-id", "controller")],
    )
    .await;
    // 无 client 头的 play：legacy 放行（CLI/TUI）
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/player/play")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    // 队列空会 409 queue_empty 等，但不应是 1423 output_lock_held
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or(serde_json::json!({}));
    assert_ne!(json["code"], 1423);
}

#[tokio::test]
async fn output_status_reports_holder() {
    let app = test_router_with_settings(settings_with_lock(30, true)).await;
    post(
        &app,
        "/api/player/output/acquire",
        Some(serde_json::json!({"name": "Pad"})),
        &[("x-melo-client-id", "pad-1")],
    )
    .await;
    let (status, body) = get(&app, "/api/player/output/status", &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["data"]["holder_client_id"], "pad-1");
    assert_eq!(body["data"]["holder_name"], "Pad");
    assert_eq!(body["data"]["allow_steal"], true);
}
