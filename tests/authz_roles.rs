use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use melo::core::config::settings::{AuthSettings, Settings};
use melo::daemon::app::test_router_with_settings;
use tower::ServiceExt;

/// 构造 admin + listener 双 token 配置。
///
/// # 参数
/// - `admin`：admin token
/// - `listener`：listener token
///
/// # 返回值
/// - `Settings`：启用鉴权的测试配置
fn settings_with_roles(admin: &str, listener: &str) -> Settings {
    let mut settings = Settings::for_test(
        std::env::temp_dir().join(format!("melo-authz-{}.db", uuid::Uuid::new_v4())),
    );
    settings.auth = AuthSettings {
        enabled: true,
        token: admin.to_string(),
        listener_token: listener.to_string(),
    };
    settings
}

/// 读取响应 JSON。
///
/// # 参数
/// - `response`：axum 响应
///
/// # 返回值
/// - `serde_json::Value`：解析后的 body
async fn body_json(response: axum::response::Response) -> serde_json::Value {
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn listener_can_list_songs_but_not_scan() {
    let app = test_router_with_settings(settings_with_roles("admin-tok", "listen-tok")).await;

    let songs = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/library/songs")
                .header("Authorization", "Bearer listen-tok")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(songs.status(), StatusCode::OK);

    let scan = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/library/scan")
                .header("Authorization", "Bearer listen-tok")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"path":"/tmp"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(scan.status(), StatusCode::FORBIDDEN);
    let json = body_json(scan).await;
    assert_eq!(json["code"], 1403);
    assert_eq!(json["msg"], "forbidden");
}

#[tokio::test]
async fn admin_can_call_scan_endpoint_without_forbidden() {
    // 路径非法会 400，但不应 403——证明 admin 过了授权表。
    let app = test_router_with_settings(settings_with_roles("admin-tok", "listen-tok")).await;
    let scan = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/library/scan")
                .header("Authorization", "Bearer admin-tok")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"path":""}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_ne!(scan.status(), StatusCode::FORBIDDEN);
    assert_ne!(scan.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(scan.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn missing_token_still_401_not_403() {
    let app = test_router_with_settings(settings_with_roles("admin-tok", "listen-tok")).await;
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/library/scan")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"path":"/tmp"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let json = body_json(response).await;
    assert_eq!(json["code"], 1401);
}

#[tokio::test]
async fn system_me_returns_role_for_tokens() {
    let app = test_router_with_settings(settings_with_roles("admin-tok", "listen-tok")).await;

    let admin_me = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/system/me")
                .header("Authorization", "Bearer admin-tok")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(admin_me.status(), StatusCode::OK);
    let admin_json = body_json(admin_me).await;
    assert_eq!(admin_json["data"]["role"], "admin");
    assert_eq!(admin_json["data"]["auth_enabled"], true);

    let listen_me = app
        .oneshot(
            Request::builder()
                .uri("/api/system/me")
                .header("Authorization", "Bearer listen-tok")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(listen_me.status(), StatusCode::OK);
    let listen_json = body_json(listen_me).await;
    assert_eq!(listen_json["data"]["role"], "listener");
}

#[tokio::test]
async fn listener_cannot_create_playlist() {
    let app = test_router_with_settings(settings_with_roles("admin-tok", "listen-tok")).await;
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/playlists")
                .header("Authorization", "Bearer listen-tok")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"name":"x","song_ids":[]}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}
