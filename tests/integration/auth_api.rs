use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use futures_util::{SinkExt, StreamExt};
use melo::core::config::settings::{AuthSettings, Settings};
use melo::daemon::app::test_router_with_settings;
use tokio::net::TcpListener;
use tokio::time::{Duration, timeout};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tower::ServiceExt;

/// 构造启用静态 token 的测试配置。
///
/// # 参数
/// - `token`：鉴权 token
///
/// # 返回值
/// - `Settings`：仅打开 auth 的测试配置
fn settings_with_auth(token: &str) -> Settings {
    let mut settings = Settings::for_test(
        std::env::temp_dir().join(format!("melo-auth-test-{}.db", uuid::Uuid::new_v4())),
    );
    settings.auth = AuthSettings {
        enabled: true,
        token: token.to_string(),
    };
    settings
}

/// 启动临时 HTTP 测试服务器。
///
/// # 参数
/// - `app`：待启动路由
///
/// # 返回值
/// - `String`：可访问基地址
async fn spawn_test_server(app: axum::Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

#[tokio::test]
async fn auth_disabled_allows_anonymous_player_status() {
    let settings = Settings::for_test(
        std::env::temp_dir().join(format!("melo-auth-off-{}.db", uuid::Uuid::new_v4())),
    );
    let app = test_router_with_settings(settings).await;
    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/player/status")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn auth_enabled_rejects_missing_and_wrong_token_with_1401() {
    let app = test_router_with_settings(settings_with_auth("correct-token")).await;

    let missing = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/player/status")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::UNAUTHORIZED);
    let missing_body = to_bytes(missing.into_body(), usize::MAX).await.unwrap();
    let missing_json: serde_json::Value = serde_json::from_slice(&missing_body).unwrap();
    assert_eq!(missing_json["code"], 1401);
    assert_eq!(missing_json["msg"], "unauthorized");

    let wrong = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/player/status")
                .header("Authorization", "Bearer wrong-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);
    let wrong_body = to_bytes(wrong.into_body(), usize::MAX).await.unwrap();
    let wrong_json: serde_json::Value = serde_json::from_slice(&wrong_body).unwrap();
    assert_eq!(wrong_json["code"], 1401);
    assert!(
        !wrong_body
            .windows(b"correct-token".len())
            .any(|w| w == b"correct-token")
    );
}

#[tokio::test]
async fn auth_enabled_accepts_correct_bearer_token() {
    let app = test_router_with_settings(settings_with_auth("correct-token")).await;
    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/player/status")
                .header("Authorization", "Bearer correct-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn health_remains_anonymous_when_auth_enabled() {
    let app = test_router_with_settings(settings_with_auth("correct-token")).await;
    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/system/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["code"], 0);
    assert_eq!(json["data"]["status"], "ok");
}

#[tokio::test]
async fn ws_rejects_missing_credentials_without_first_frame() {
    let app = test_router_with_settings(settings_with_auth("ws-secret")).await;
    let base_url = spawn_test_server(app).await;
    let ws_url = base_url.replace("http://", "ws://") + "/api/ws/library";

    let (stream, response) = connect_async(&ws_url)
        .await
        .expect("upgrade should succeed");
    assert_eq!(response.status(), StatusCode::SWITCHING_PROTOCOLS);
    let (mut sink, mut reader) = stream.split();

    // 不发送 auth 首帧，应在 3s 内收到 unauthorized 并关闭。
    let message = timeout(Duration::from_secs(5), reader.next())
        .await
        .expect("waiting for auth error timed out")
        .expect("ws closed early")
        .expect("ws read failed");
    match message {
        Message::Text(text) => {
            let json: serde_json::Value = serde_json::from_str(&text).unwrap();
            assert_eq!(json["type"], "error");
            assert_eq!(json["code"], 1401);
        }
        other => panic!("expected unauthorized text frame, got {other:?}"),
    }
    let _ = sink.close().await;
}

#[tokio::test]
async fn ws_accepts_media_ticket_but_not_static_query_token() {
    let app = test_router_with_settings(settings_with_auth("ws-secret")).await;
    let base_url = spawn_test_server(app).await;
    let status = reqwest::Client::new()
        .get(format!("{base_url}/api/auth/status"))
        .bearer_auth("ws-secret")
        .send()
        .await
        .unwrap();
    let ticket = status.headers()["x-melo-media-ticket"].to_str().unwrap();
    let endpoint = base_url.replace("http://", "ws://") + "/api/ws/library";
    assert!(
        connect_async(format!("{endpoint}?token=ws-secret"))
            .await
            .is_err()
    );
    let ws_url = format!("{endpoint}?token={ticket}");

    let (stream, response) = connect_async(&ws_url)
        .await
        .expect("upgrade with query token");
    assert_eq!(response.status(), StatusCode::SWITCHING_PROTOCOLS);
    let (_sink, mut reader) = stream.split();

    // 鉴权通过后不会立刻推送库事件；确认连接保持打开一小段时间即可。
    let idle = timeout(Duration::from_millis(200), reader.next()).await;
    assert!(
        idle.is_err(),
        "authorized ws should stay open without immediate close frame"
    );
}

#[tokio::test]
async fn ws_accepts_authorization_header() {
    let app = test_router_with_settings(settings_with_auth("ws-secret")).await;
    let base_url = spawn_test_server(app).await;
    let ws_url = base_url.replace("http://", "ws://") + "/api/ws/library";
    let mut request = ws_url.into_client_request().unwrap();
    request
        .headers_mut()
        .insert("Authorization", "Bearer ws-secret".parse().unwrap());

    let (stream, response) = connect_async(request).await.expect("upgrade with bearer");
    assert_eq!(response.status(), StatusCode::SWITCHING_PROTOCOLS);
    let (_sink, mut reader) = stream.split();
    let idle = timeout(Duration::from_millis(200), reader.next()).await;
    assert!(idle.is_err(), "authorized bearer ws should stay open");
}

#[tokio::test]
async fn ws_accepts_first_frame_auth() {
    let app = test_router_with_settings(settings_with_auth("ws-secret")).await;
    let base_url = spawn_test_server(app).await;
    let ws_url = base_url.replace("http://", "ws://") + "/api/ws/library";
    let (stream, response) = connect_async(&ws_url).await.unwrap();
    assert_eq!(response.status(), StatusCode::SWITCHING_PROTOCOLS);
    let (mut sink, mut reader) = stream.split();

    sink.send(Message::Text(
        r#"{"type":"auth","token":"ws-secret"}"#.into(),
    ))
    .await
    .unwrap();

    let idle = timeout(Duration::from_millis(200), reader.next()).await;
    assert!(
        idle.is_err(),
        "first-frame auth should keep the connection open"
    );
}

#[test]
fn openapi_includes_bearer_security_scheme() {
    let json = melo::api::docs::openapi_json();
    assert!(
        json.contains("bearerAuth") || json.contains("http"),
        "openapi should declare bearer security scheme"
    );
    assert!(
        json.contains("\"scheme\": \"bearer\"") || json.contains("\"scheme\":\"bearer\""),
        "openapi security scheme should be http bearer"
    );
}
