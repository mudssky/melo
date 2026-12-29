use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use axum::http::{HeaderMap, HeaderValue, header};

use crate::core::config::settings::AuthSettings;
use crate::daemon::auth::{
    assert_auth_for_bind, constant_time_eq, extract_bearer_token, extract_query_token,
    is_authorized, is_authorized_with_query, token_matches,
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
    assert!(is_authorized(&auth, &HeaderMap::new()));
}

#[test]
fn is_authorized_requires_matching_bearer_when_enabled() {
    let auth = auth_with_token("correct");
    assert!(!is_authorized(&auth, &HeaderMap::new()));

    let mut wrong = HeaderMap::new();
    wrong.insert(
        header::AUTHORIZATION,
        HeaderValue::from_static("Bearer wrong"),
    );
    assert!(!is_authorized(&auth, &wrong));

    let mut ok = HeaderMap::new();
    ok.insert(
        header::AUTHORIZATION,
        HeaderValue::from_static("Bearer correct"),
    );
    assert!(is_authorized(&auth, &ok));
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

#[test]
fn is_authorized_with_query_token_matches() {
    let auth = auth_with_token("q-token");
    assert!(is_authorized_with_query(
        &auth,
        &HeaderMap::new(),
        Some("q-token")
    ));
    assert!(!is_authorized_with_query(
        &auth,
        &HeaderMap::new(),
        Some("wrong")
    ));
}

#[test]
fn extract_query_token_decodes_percent_encoded_token() {
    let uri: axum::http::Uri = "/api/library/songs/1/stream?token=a%2Bb%20c"
        .parse()
        .unwrap();
    assert_eq!(extract_query_token(&uri).as_deref(), Some("a+b c"));
}
