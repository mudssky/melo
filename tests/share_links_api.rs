use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use melo::core::config::settings::{AuthSettings, Settings};
use melo::daemon::app::test_router_with_settings;
use tower::ServiceExt;

/// 启用 admin 鉴权的测试配置。
///
/// # 参数
/// - `admin`：admin token
///
/// # 返回值
/// - `Settings`
fn settings_auth(admin: &str) -> Settings {
    let mut settings = Settings::for_test(
        std::env::temp_dir().join(format!("melo-share-{}.db", uuid::Uuid::new_v4())),
    );
    settings.auth = AuthSettings {
        enabled: true,
        token: admin.to_string(),
        listener_token: String::new(),
    };
    settings
}

async fn json_body(response: axum::response::Response) -> serde_json::Value {
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn share_create_returns_token_once_and_scan_forbidden() {
    let app = test_router_with_settings(settings_auth("admin-secret")).await;

    let created = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/shares")
                .header("Authorization", "Bearer admin-secret")
                .header("content-type", "application/json")
                .body(Body::from(
                    r#"{"scope":"library","ttl_hours":2,"label":"guest"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::OK);
    let created_json = json_body(created).await;
    let token = created_json["data"]["token"].as_str().unwrap().to_string();
    assert!(!token.is_empty());
    let share_id = created_json["data"]["id"].as_str().unwrap().to_string();

    // list 无明文
    let listed = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/shares")
                .header("Authorization", "Bearer admin-secret")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(listed.status(), StatusCode::OK);
    let list_json = json_body(listed).await;
    let body = list_json.to_string();
    assert!(!body.contains(&token));
    assert!(body.contains(&share_id));

    // share 可读 songs
    let songs = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/library/songs")
                .header("Authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(songs.status(), StatusCode::OK);

    // share 不可 scan
    let scan = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/library/scan")
                .header("Authorization", format!("Bearer {token}"))
                .header("content-type", "application/json")
                .body(Body::from(r#"{"path":"/tmp"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(scan.status(), StatusCode::FORBIDDEN);
    let scan_json = json_body(scan).await;
    assert_eq!(scan_json["code"], 1403);

    // me 带 share
    let me = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/system/me")
                .header("Authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let me_json = json_body(me).await;
    assert_eq!(me_json["data"]["role"], "listener");
    assert_eq!(me_json["data"]["share_id"], share_id);

    // 撤销后 401
    let revoked = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/shares/{share_id}"))
                .header("Authorization", "Bearer admin-secret")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(revoked.status(), StatusCode::OK);

    let after = app
        .oneshot(
            Request::builder()
                .uri("/api/library/songs")
                .header("Authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(after.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn listener_cannot_create_share() {
    let mut settings = settings_auth("admin-secret");
    settings.auth.listener_token = "listen-secret".into();
    let app = test_router_with_settings(settings).await;
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/shares")
                .header("Authorization", "Bearer listen-secret")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"scope":"library","ttl_hours":1}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}
