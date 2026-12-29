use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use axum::http::{HeaderMap, HeaderValue, header};

use crate::core::config::settings::AuthSettings;
use crate::daemon::auth::{
    AuthSessions, assert_auth_for_bind, authorize, constant_time_eq, extract_bearer_token,
    extract_query_token, token_matches,
};

/// 构造开启鉴权的个人测试配置。
fn auth_with_token(token: &str) -> AuthSettings {
    AuthSettings {
        enabled: true,
        token: token.to_string(),
    }
}

#[test]
fn constant_time_eq_matches_equal_tokens() {
    assert!(constant_time_eq("secret", "secret"));
    assert!(!constant_time_eq("secret", "Secret"));
    assert!(!constant_time_eq("secret", "secre"));
}

#[test]
fn extract_bearer_token_parses_header() {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::AUTHORIZATION,
        HeaderValue::from_static("Bearer abc"),
    );
    assert_eq!(extract_bearer_token(&headers), Some("abc"));
}

#[test]
fn is_authorized_short_circuits_when_disabled() {
    let auth = AuthSettings {
        enabled: false,
        token: "x".to_string(),
    };
    assert!(authorize(
        &auth,
        &AuthSessions::default(),
        &HeaderMap::new(),
        None
    ));
}

#[test]
fn is_authorized_requires_matching_bearer_when_enabled() {
    let auth = auth_with_token("correct");
    assert!(!authorize(
        &auth,
        &AuthSessions::default(),
        &HeaderMap::new(),
        None
    ));

    let mut wrong = HeaderMap::new();
    wrong.insert(
        header::AUTHORIZATION,
        HeaderValue::from_static("Bearer wrong"),
    );
    assert!(!authorize(&auth, &AuthSessions::default(), &wrong, None));

    let mut ok = HeaderMap::new();
    ok.insert(
        header::AUTHORIZATION,
        HeaderValue::from_static("Bearer correct"),
    );
    assert!(authorize(&auth, &AuthSessions::default(), &ok, None));
}

#[test]
fn token_matches_checks_trimmed_secret() {
    let auth = auth_with_token("owner-tok");
    assert!(token_matches(&auth, "owner-tok"));
    assert!(token_matches(&auth, "  owner-tok  "));
    assert!(!token_matches(&auth, "nope"));
    assert!(!token_matches(&auth, ""));
}

#[test]
fn assert_auth_for_bind_allows_loopback_without_auth() {
    let auth = AuthSettings::default();
    let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 38123);
    assert!(assert_auth_for_bind(addr, &auth).is_ok());
}

#[test]
fn assert_auth_for_bind_rejects_non_loopback_without_auth() {
    let auth = AuthSettings::default();
    let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(0, 0, 0, 0)), 38123);
    assert!(assert_auth_for_bind(addr, &auth).is_err());
}

#[test]
fn assert_auth_for_bind_rejects_enabled_empty_token_on_lan() {
    let auth = AuthSettings {
        enabled: true,
        token: String::new(),
    };
    let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 2)), 38123);
    assert!(assert_auth_for_bind(addr, &auth).is_err());
}

#[test]
fn assert_auth_for_bind_allows_non_loopback_with_token() {
    let auth = auth_with_token("secret");
    let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(0, 0, 0, 0)), 38123);
    assert!(assert_auth_for_bind(addr, &auth).is_ok());
}

#[tokio::test]
async fn tickets_expire_and_cannot_replace_login_credentials() {
    let auth = auth_with_token("q-token");
    let sessions = AuthSessions::default();
    let mut headers = HeaderMap::new();
    let media = sessions.issue_media_ticket();
    assert!(authorize(&auth, &sessions, &headers, Some(&media)));
    assert!(!authorize(&auth, &sessions, &headers, Some("q-token")));
    assert!(!authorize(
        &auth,
        &sessions,
        &headers,
        Some(&sessions.media.issue(0))
    ));
    headers.insert(
        header::COOKIE,
        format!("melo_session={media}").parse().unwrap(),
    );
    assert!(!authorize(&auth, &sessions, &headers, None));
    let cookie = sessions.issue_cookie().await.unwrap();
    headers.insert(
        header::COOKIE,
        format!("melo_session={cookie}").parse().unwrap(),
    );
    assert!(authorize(&auth, &sessions, &headers, None));
    sessions.revoke_cookie(&headers).await;
    assert!(!authorize(&auth, &sessions, &headers, None));
}

#[tokio::test]
async fn persistent_cookie_survives_restart_revokes_on_logout_and_invalidates_on_token_rotation() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("melo.db");
    let mut settings = crate::core::config::settings::Settings::for_test(db_path);
    settings.auth = auth_with_token("initial-secret-token");
    crate::core::db::bootstrap::DatabaseBootstrap::new(&settings)
        .init()
        .await
        .unwrap();
    let pool = crate::core::db::connection::connect(&settings)
        .await
        .unwrap();

    // 1. 首次登录签发会话 Cookie，并落盘哈希摘要（不存明文）
    let first_boot = AuthSessions::load_persistent(pool.clone(), &settings.auth)
        .await
        .unwrap();
    let cookie = first_boot.issue_cookie().await.unwrap();
    let mut headers = HeaderMap::new();
    headers.insert(
        header::COOKIE,
        format!("melo_session={cookie}").parse().unwrap(),
    );
    assert!(authorize(&settings.auth, &first_boot, &headers, None));

    // 2. 模拟 daemon 重启：新 AuthSessions 从 SQLite 恢复同一会话，无需重输 token
    let after_restart = AuthSessions::load_persistent(pool.clone(), &settings.auth)
        .await
        .unwrap();
    assert!(authorize(&settings.auth, &after_restart, &headers, None));

    // 3. 登出后立即失效，再次重启也不可复用
    after_restart.revoke_cookie(&headers).await;
    assert!(!authorize(&settings.auth, &after_restart, &headers, None));
    let after_logout_restart = AuthSessions::load_persistent(pool.clone(), &settings.auth)
        .await
        .unwrap();
    assert!(!authorize(
        &settings.auth,
        &after_logout_restart,
        &headers,
        None
    ));

    // 4. 重新登录后轮换 MELO_API_TOKEN 并重启，旧令牌签发的会话必须自动失效
    let cookie2 = after_logout_restart.issue_cookie().await.unwrap();
    let mut headers2 = HeaderMap::new();
    headers2.insert(
        header::COOKIE,
        format!("melo_session={cookie2}").parse().unwrap(),
    );
    let rotated_auth = auth_with_token("rotated-secret-token");
    let after_rotation = AuthSessions::load_persistent(pool, &rotated_auth)
        .await
        .unwrap();
    assert!(!authorize(&rotated_auth, &after_rotation, &headers2, None));
}

#[test]
fn extract_query_token_decodes_percent_encoded_token() {
    let uri: axum::http::Uri = "/api/library/songs/1/stream?token=a%2Bb%20c"
        .parse()
        .unwrap();
    assert_eq!(extract_query_token(&uri).as_deref(), Some("a+b c"));
}

#[test]
fn query_ticket_is_only_accepted_on_media_read_routes() {
    use axum::extract::Request;
    for (method, path, accepted) in [
        ("GET", "/api/library/songs/1/stream", true),
        ("HEAD", "/api/library/songs/1/artwork", true),
        ("GET", "/api/library/songs/1", false),
        ("POST", "/api/system/shutdown", false),
        ("POST", "/api/library/songs/1/stream", false),
    ] {
        let request = Request::builder()
            .uri(format!("{path}?token=ticket"))
            .method(method)
            .body(axum::body::Body::empty())
            .unwrap();
        assert_eq!(super::media_query(&request).is_some(), accepted);
    }
}
