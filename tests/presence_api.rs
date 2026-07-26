use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use tower::ServiceExt;

use melo::core::config::settings::{AuthSettings, Settings};
use melo::daemon::app::test_router_with_settings;
use melo::domain::player::presence::ClientPresenceRegistry;
use std::time::{Duration, Instant};

fn settings_with_auth(token: &str) -> Settings {
    let mut settings =
        Settings::for_test(std::env::temp_dir().join(format!("melo-presence-{}.db", uuid_like())));
    settings.auth = AuthSettings {
        enabled: true,
        token: token.to_string(),
        listener_token: String::new(),
    };
    settings
}

fn uuid_like() -> String {
    format!(
        "{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    )
}

fn data_from_body(body: &[u8]) -> serde_json::Value {
    let json: serde_json::Value = serde_json::from_slice(body).unwrap();
    json["data"].clone()
}

#[tokio::test]
async fn clients_list_requires_auth_when_enabled() {
    let app = test_router_with_settings(settings_with_auth("secret")).await;
    let response = app
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/system/clients")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["code"], 1401);
}

#[tokio::test]
async fn dual_hello_lists_two_clients() {
    let settings = Settings::for_test(
        std::env::temp_dir().join(format!("melo-presence-dual-{}.db", uuid_like())),
    );
    let app = test_router_with_settings(settings).await;

    for (id, name) in [("client-a", "Alpha"), ("client-b", "Beta")] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/system/clients/hello")
                    .header("content-type", "application/json")
                    .header("user-agent", "MeloTest/1.0")
                    .body(Body::from(format!(
                        r#"{{"client_id":"{id}","name":"{name}","mode":"local"}}"#
                    )))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    let list = app
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/system/clients")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(list.status(), StatusCode::OK);
    let body = to_bytes(list.into_body(), usize::MAX).await.unwrap();
    let data = data_from_body(&body);
    let items = data["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    let ids: Vec<&str> = items
        .iter()
        .map(|item| item["client_id"].as_str().unwrap())
        .collect();
    assert!(ids.contains(&"client-a"));
    assert!(ids.contains(&"client-b"));
    assert!(items.iter().all(|item| item["holds_output_lock"] == false));
    // 无 token 字段
    let text = String::from_utf8_lossy(&body);
    assert!(!text.contains("secret"));
}

#[tokio::test]
async fn presence_ttl_unit_expires() {
    // 集成层复用 registry 短 TTL：HTTP 默认 60s 不便等，测 registry 契约。
    let registry = ClientPresenceRegistry::with_limits(Duration::from_millis(30), 10);
    let t0 = Instant::now();
    registry.hello("gone", Some("G".into()), None, None, t0);
    assert_eq!(registry.len(t0), 1);
    assert_eq!(registry.len(t0 + Duration::from_millis(50)), 0);
}

#[tokio::test]
async fn hello_rejects_empty_client_id() {
    let settings = Settings::for_test(
        std::env::temp_dir().join(format!("melo-presence-empty-{}.db", uuid_like())),
    );
    let app = test_router_with_settings(settings).await;
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/system/clients/hello")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"client_id":"  "}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}
