use crate::core::config::settings::DaemonSettings;
use crate::daemon::server::{
    CorsMode, is_cors_origin_allowed, is_dev_cors_origin, is_loopback_host,
    is_tauri_desktop_origin, resolve_cors_mode,
};

#[test]
fn resolve_cors_mode_uses_allowlist_when_origins_configured() {
    let daemon = DaemonSettings {
        host: "0.0.0.0".to_string(),
        cors_origins: vec!["https://music.example.com".to_string()],
        ..DaemonSettings::default()
    };
    assert_eq!(resolve_cors_mode(&daemon), CorsMode::Allowlist);
}

#[test]
fn resolve_cors_mode_uses_dev_predicate_on_loopback_without_list() {
    let daemon = DaemonSettings {
        host: "127.0.0.1".to_string(),
        cors_origins: Vec::new(),
        ..DaemonSettings::default()
    };
    assert_eq!(resolve_cors_mode(&daemon), CorsMode::DevPredicate);
    assert!(is_loopback_host("localhost"));
    assert!(is_loopback_host("::1"));
}

#[test]
fn resolve_cors_mode_denies_cross_origin_on_non_loopback_without_list() {
    let daemon = DaemonSettings {
        host: "0.0.0.0".to_string(),
        cors_origins: Vec::new(),
        ..DaemonSettings::default()
    };
    assert_eq!(resolve_cors_mode(&daemon), CorsMode::DenyCrossOrigin);
}

#[test]
fn allowlist_matches_exact_origin_only() {
    let list = vec![
        "https://music.example.com".to_string(),
        "http://192.168.1.10:5173".to_string(),
    ];
    assert!(is_cors_origin_allowed(
        CorsMode::Allowlist,
        &list,
        "https://music.example.com"
    ));
    assert!(is_cors_origin_allowed(
        CorsMode::Allowlist,
        &list,
        "http://192.168.1.10:5173"
    ));
    assert!(!is_cors_origin_allowed(
        CorsMode::Allowlist,
        &list,
        "https://evil.example.com"
    ));
}

#[test]
fn dev_predicate_accepts_local_vite_and_tauri() {
    assert!(is_dev_cors_origin("http://localhost:5173"));
    assert!(is_dev_cors_origin("http://127.0.0.1:4173"));
    assert!(is_dev_cors_origin("tauri://localhost"));
    assert!(is_dev_cors_origin("https://tauri.localhost"));
    assert!(!is_dev_cors_origin("https://evil.example.com"));
}

#[test]
fn deny_cross_origin_rejects_all_origins() {
    assert!(!is_cors_origin_allowed(
        CorsMode::DenyCrossOrigin,
        &[],
        "http://localhost:5173"
    ));
}

#[test]
fn cors_mode_labels_are_stable_for_logs() {
    assert_eq!(CorsMode::Allowlist.as_str(), "allowlist");
    assert_eq!(CorsMode::DevPredicate.as_str(), "dev_predicate");
    assert_eq!(CorsMode::DenyCrossOrigin.as_str(), "deny_cross_origin");
}

#[test]
fn dev_rejects_similar_domains_untrusted_ports_and_opaque_origins() {
    for origin in [
        "http://localhost.example.org",
        "http://127.0.0.1.example.org:5173",
        "http://localhost:8888",
        "tauri://other",
        "null",
        "*",
    ] {
        assert!(!is_dev_cors_origin(origin), "accepted {origin}");
    }
}

#[tokio::test]
async fn cross_origin_guard_runs_before_shutdown_and_ws_upgrade() {
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;
    let app = crate::daemon::app::test_router().await;
    for (uri, method) in [("/api/ws/player", "GET"), ("/api/system/shutdown", "POST")] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(uri)
                    .method(method)
                    .header("Origin", "https://localhost.example.org")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }
}

#[tokio::test]
async fn allowlisted_origin_can_use_credentialed_playback_preflight() {
    use axum::{
        body::Body,
        http::{Request, StatusCode, header},
    };
    use tower::ServiceExt;
    let dir = tempfile::tempdir().unwrap();
    let mut settings =
        crate::core::config::settings::Settings::for_test(dir.path().join("cors.db"));
    settings.daemon.cors_origins = vec!["https://music.example.org".into()];
    let app = crate::daemon::app::test_router_with_settings(settings).await;
    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/player/play")
                .method("OPTIONS")
                .header(header::ORIGIN, "https://music.example.org")
                .header(header::ACCESS_CONTROL_REQUEST_METHOD, "POST")
                .header(
                    header::ACCESS_CONTROL_REQUEST_HEADERS,
                    "x-melo-playback-target, x-melo-client-id",
                )
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::ACCESS_CONTROL_ALLOW_CREDENTIALS],
        "true"
    );
    assert_eq!(
        response.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN],
        "https://music.example.org"
    );
    assert!(
        response.headers()[header::ACCESS_CONTROL_ALLOW_HEADERS]
            .to_str()
            .unwrap()
            .contains("x-melo-playback-target")
    );
}

#[test]
fn tauri_desktop_origins_are_allowed_across_all_cors_modes_while_web_origins_stay_denied() {
    for origin in [
        "tauri://localhost",
        "asset://localhost",
        "http://tauri.localhost",
        "https://tauri.localhost",
    ] {
        assert!(is_tauri_desktop_origin(origin));
        assert!(is_cors_origin_allowed(
            CorsMode::DenyCrossOrigin,
            &[],
            origin
        ));
        assert!(is_cors_origin_allowed(
            CorsMode::Allowlist,
            &["https://music.example.com".to_string()],
            origin
        ));
    }

    for rejected in [
        "tauri://other",
        "https://evil.example.com",
        "http://localhost:5173",
        "null",
        "*",
    ] {
        assert!(!is_tauri_desktop_origin(rejected));
        assert!(!is_cors_origin_allowed(
            CorsMode::DenyCrossOrigin,
            &[],
            rejected
        ));
    }
}

#[tokio::test]
async fn non_loopback_auth_daemon_allows_tauri_desktop_origin_and_enforces_bearer_token() {
    use axum::{
        body::Body,
        http::{Request, StatusCode, header},
    };
    use tower::ServiceExt;

    let dir = tempfile::tempdir().unwrap();
    let mut settings =
        crate::core::config::settings::Settings::for_test(dir.path().join("desktop-cors.db"));
    settings.daemon.host = "0.0.0.0".to_string();
    settings.daemon.cors_origins = Vec::new();
    settings.auth.enabled = true;
    settings.auth.token = "test-remote-token-123".to_string();
    let app = crate::daemon::app::test_router_with_settings(settings).await;

    // 1. OPTIONS 预检放行 Tauri 桌面端来源
    let preflight = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/system/me")
                .method("OPTIONS")
                .header(header::HOST, "melo.example.local")
                .header(header::ORIGIN, "tauri://localhost")
                .header(header::ACCESS_CONTROL_REQUEST_METHOD, "GET")
                .header(header::ACCESS_CONTROL_REQUEST_HEADERS, "authorization")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(preflight.status(), StatusCode::OK);
    assert_eq!(
        preflight.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN],
        "tauri://localhost"
    );

    // 2. GET /api/health 携带 Tauri Origin 放行
    let health = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/health")
                .method("GET")
                .header(header::HOST, "melo.example.local")
                .header(header::ORIGIN, "tauri://localhost")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(health.status(), StatusCode::OK);
    assert_eq!(
        health.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN],
        "tauri://localhost"
    );

    // 3. 业务鉴权接口仍强制校验 Bearer Token（无 token -> 401，正确 token -> 200）
    let unauth = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/system/me")
                .method("GET")
                .header(header::HOST, "melo.example.local")
                .header(header::ORIGIN, "tauri://localhost")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

    let authed = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/system/me")
                .method("GET")
                .header(header::HOST, "melo.example.local")
                .header(header::ORIGIN, "tauri://localhost")
                .header(header::AUTHORIZATION, "Bearer test-remote-token-123")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(authed.status(), StatusCode::OK);
    assert_eq!(
        authed.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN],
        "tauri://localhost"
    );

    // 4. 非 Tauri 普通跨站 Origin 仍严格 403 拦截
    let blocked = app
        .oneshot(
            Request::builder()
                .uri("/api/health")
                .method("GET")
                .header(header::HOST, "melo.example.local")
                .header(header::ORIGIN, "https://evil.example.com")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(blocked.status(), StatusCode::FORBIDDEN);
}
