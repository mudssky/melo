use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use tower::ServiceExt;

/// 校验 seek 目标解析：绝对秒与相对偏移。
#[test]
fn parse_seek_target_supports_absolute_and_relative() {
    assert_eq!(
        melo::api::player::parse_seek_target("30", 12.0).unwrap(),
        30.0
    );
    assert_eq!(
        melo::api::player::parse_seek_target("+5s", 10.0).unwrap(),
        15.0
    );
    assert_eq!(
        melo::api::player::parse_seek_target("-10s", 20.0).unwrap(),
        10.0
    );
    assert_eq!(
        melo::api::player::parse_seek_target("+1m", 5.0).unwrap(),
        65.0
    );
    assert_eq!(
        melo::api::player::parse_seek_target("-1m", 30.0).unwrap(),
        0.0
    );
    assert!(melo::api::player::parse_seek_target("", 0.0).is_err());
    assert!(melo::api::player::parse_seek_target("abc", 0.0).is_err());
}

/// 追加一首曲目并选中为当前项，便于 seek 测试建立前置条件。
///
/// # 参数
/// - `app`：测试路由
/// - `song_id`：歌曲 ID
///
/// # 返回值
/// - 无
async fn seed_current_track(app: axum::Router, song_id: i64) {
    let add = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/queue/add")
                .header("content-type", "application/json")
                .body(Body::from(format!(
                    r#"{{"items":[{{"song_id":{song_id},"path":"tests/fixtures/full_test.mp3","title":"Blue Bird","duration_seconds":212.0}}]}}"#
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(add.status(), StatusCode::OK);

    let play = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/queue/play")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"index":0}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(play.status(), StatusCode::OK);
}

/// 无当前曲目时 seek 返回业务错误。
#[tokio::test]
async fn seek_endpoint_rejects_when_queue_is_empty() {
    let app = melo::daemon::app::test_router().await;
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/player/seek")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"target":"30"}"#))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_ne!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_ne!(payload["code"], 0);
}

/// 有当前曲目时 seek 更新 position_seconds。
#[tokio::test]
async fn seek_endpoint_updates_position_seconds() {
    let app = melo::daemon::app::test_router().await;
    seed_current_track(app.clone(), 1).await;

    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/player/seek")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"target":"30"}"#))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(payload["code"], 0);
    assert_eq!(payload["data"]["position_seconds"], 30.0);
}

/// 相对 seek 基于当前 position 计算。
#[tokio::test]
async fn seek_endpoint_supports_relative_offsets() {
    let app = melo::daemon::app::test_router().await;
    seed_current_track(app.clone(), 2).await;

    let absolute = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/player/seek")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"target":"40"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(absolute.status(), StatusCode::OK);

    let relative = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/player/seek")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"target":"+5s"}"#))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(relative.status(), StatusCode::OK);
    let body = to_bytes(relative.into_body(), usize::MAX).await.unwrap();
    let payload: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(payload["code"], 0);
    assert_eq!(payload["data"]["position_seconds"], 45.0);
}

/// system/config 返回脱敏后的生效配置。
#[tokio::test]
async fn system_config_endpoint_returns_public_settings() {
    let app = melo::daemon::app::test_router().await;
    let response = app
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/system/config")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(payload["code"], 0);
    assert!(payload["data"]["database"]["path"].is_string());
    assert!(payload["data"]["daemon"]["host"].is_string());
    assert!(payload["data"]["player"]["backend"].is_string());
}
