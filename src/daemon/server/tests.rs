use crate::core::config::settings::DaemonSettings;
use crate::daemon::server::{
    CorsMode, is_cors_origin_allowed, is_dev_cors_origin, is_loopback_host, resolve_cors_mode,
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
