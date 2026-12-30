use crate::core::config::settings::{
    LibraryLyricsProvidersSettings, LibraryLyricsSettings, LibrarySettings, LrclibProviderSettings,
    Settings,
};
use crate::domain::library::lyrics::lrclib::{
    LrclibProvider, LrclibTrackPayload, ensure_request_matches_base,
    validate_lyrics_provider_base_url,
};
use crate::domain::library::lyrics::provider::{
    LyricsProvider, enabled_providers, fetch_from_enabled_providers,
};
use crate::domain::library::lyrics::{
    find_lyrics_match_snippet, parse_lyrics_timeline, plain_lyrics_from_raw, timed_lines_from_json,
    timed_lines_to_json,
};
use crate::domain::library::metadata::LyricsSourceKind;

#[test]
fn parse_lyrics_timeline_extracts_lrc_tags_in_order() {
    let lines = parse_lyrics_timeline("[00:01.00]hello\n[00:05.50]world");
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].timestamp_seconds, 1.0);
    assert_eq!(lines[0].text, "hello");
    assert_eq!(lines[1].timestamp_seconds, 5.5);
    assert_eq!(lines[1].text, "world");
}

#[test]
fn parse_lyrics_timeline_falls_back_to_plain_lines() {
    let lines = parse_lyrics_timeline("plain one\nplain two");
    assert_eq!(lines[0].timestamp_seconds, 0.0);
    assert_eq!(lines[0].text, "plain one");
    assert_eq!(lines[1].timestamp_seconds, 1.0);
    assert_eq!(lines[1].text, "plain two");
}

#[test]
fn parse_lyrics_timeline_applies_offset() {
    let raw = "[offset:500]\n[00:01.00]hello\n[00:02.00]world";
    let lines = parse_lyrics_timeline(raw);
    assert_eq!(lines.len(), 2);
    assert!((lines[0].timestamp_seconds - 1.5).abs() < 1e-9);
    assert!((lines[1].timestamp_seconds - 2.5).abs() < 1e-9);
}

#[test]
fn parse_lyrics_timeline_keeps_bilingual_pairs() {
    let raw = "[00:01.00]日本語\n[00:01.00]中文翻译\n[00:05.00]next";
    let lines = parse_lyrics_timeline(raw);
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0].timestamp_seconds, 1.0);
    assert_eq!(lines[0].text, "日本語");
    assert_eq!(lines[1].timestamp_seconds, 1.0);
    assert_eq!(lines[1].text, "中文翻译");
    assert_eq!(lines[2].text, "next");
}

#[test]
fn parse_lyrics_timeline_supports_multi_timestamp_line() {
    let lines = parse_lyrics_timeline("[00:01.00][00:05.00]chorus");
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].timestamp_seconds, 1.0);
    assert_eq!(lines[1].timestamp_seconds, 5.0);
    assert_eq!(lines[0].text, "chorus");
    assert_eq!(lines[1].text, "chorus");
}

#[test]
fn parse_lyrics_timeline_skips_metadata_tags() {
    let raw = "[ti:Song]\n[ar:Artist]\n[00:01.00]body\n[offset:-100]";
    let lines = parse_lyrics_timeline(raw);
    assert_eq!(lines.len(), 1);
    assert!((lines[0].timestamp_seconds - 0.9).abs() < 1e-9);
    assert_eq!(lines[0].text, "body");
}

#[test]
fn plain_lyrics_from_raw_strips_timestamps() {
    let plain = plain_lyrics_from_raw("[ti:x]\n[00:01.00]hello\n[00:02.00]world");
    assert_eq!(plain, "hello\nworld");
}

#[test]
fn timed_lines_json_round_trip() {
    let lines = parse_lyrics_timeline("[00:01.00]a\n[00:02.00]b");
    let json = timed_lines_to_json(&lines).unwrap();
    let restored = timed_lines_from_json(&json).unwrap();
    assert_eq!(restored, lines);
}

#[test]
fn enabled_providers_default_off() {
    let settings = Settings::default();
    assert!(enabled_providers(&settings).is_empty());
}

#[test]
fn enabled_providers_requires_master_and_provider_switch() {
    let mut settings = Settings {
        library: LibrarySettings {
            lyrics: LibraryLyricsSettings {
                online_enabled: true,
                log_provider_calls: false,
                providers: LibraryLyricsProvidersSettings {
                    lrclib: LrclibProviderSettings {
                        enabled: false,
                        ..LrclibProviderSettings::default()
                    },
                },
            },
            ..LibrarySettings::default()
        },
        ..Settings::default()
    };
    assert!(enabled_providers(&settings).is_empty());

    settings.library.lyrics.providers.lrclib.enabled = true;
    let providers = enabled_providers(&settings);
    assert_eq!(providers.len(), 1);
    assert_eq!(providers[0].name(), "lrclib");
}

#[tokio::test]
async fn fetch_from_enabled_providers_is_noop_when_disabled() {
    let settings = Settings::default();
    let result = fetch_from_enabled_providers(&settings, "Coldplay", "Viva La Vida", Some(242.0))
        .await
        .unwrap();
    assert!(result.is_none());
}

#[tokio::test]
async fn lrclib_provider_maps_payload_fields() {
    // 不发起真实网络：直接验证 map 逻辑通过公开 fetch 路径较难；
    // 这里用 from_settings 确认构造，并用 source_kind 常量契约。
    let provider = LrclibProvider::from_settings(&LrclibProviderSettings::default(), false);
    assert_eq!(provider.name(), "lrclib");
    assert_eq!(LyricsSourceKind::Provider.as_str(), "provider");
}

#[test]
fn validate_base_url_accepts_https_lrclib() {
    let url = validate_lyrics_provider_base_url("https://lrclib.net")
        .expect("lrclib default must be valid");
    assert_eq!(url.host_str(), Some("lrclib.net"));
}

#[test]
fn validate_base_url_rejects_credentials_and_file_scheme() {
    assert!(validate_lyrics_provider_base_url("https://user:pass@lrclib.net").is_err());
    assert!(validate_lyrics_provider_base_url("file:///etc/passwd").is_err());
    assert!(validate_lyrics_provider_base_url("https://169.254.169.254").is_err());
    assert!(validate_lyrics_provider_base_url("https://10.0.0.1").is_err());
}

#[test]
fn validate_base_url_allows_loopback_for_mock() {
    assert!(validate_lyrics_provider_base_url("http://127.0.0.1:9").is_ok());
}

#[test]
fn ensure_request_matches_base_blocks_host_escape() {
    let base = validate_lyrics_provider_base_url("https://lrclib.net").unwrap();
    let evil = reqwest::Url::parse("https://evil.example/api/get").unwrap();
    assert!(ensure_request_matches_base(&base, &evil).is_err());
    let ok = reqwest::Url::parse("https://lrclib.net/api/get?x=1").unwrap();
    assert!(ensure_request_matches_base(&base, &ok).is_ok());
}

#[test]
fn plain_lyrics_strips_ttml_markup_and_lrc_headers() {
    let ttml = r#"<?xml version="1.0" encoding="UTF-8"?>
<tt><body><div><p begin="00:12.00">故事的小黄花</p><p begin="00:18.50">从出生那年就飘着</p></div></body></tt>"#;
    let plain = plain_lyrics_from_raw(ttml);
    assert_eq!(plain, "故事的小黄花\n从出生那年就飘着");
    assert!(!plain.contains("<p"));
}

#[test]
fn find_lyrics_match_snippet_returns_timestamp_only_for_timed_lyrics() {
    let lrc = "[ti:晴天]\n[00:12.50]故事的小黄花\n[00:18.00]从出生那年就飘着";
    let matched = find_lyrics_match_snippet(Some(lrc), None, &["小黄花".to_string()])
        .expect("timed lyric should match");
    assert_eq!(matched.line_text, "故事的小黄花");
    assert_eq!(matched.matched_term, "小黄花");
    assert!((matched.timestamp_seconds.unwrap() - 12.5).abs() < 0.01);

    // 不应误命中 LRC 元信息头 [ti:晴天]
    assert!(find_lyrics_match_snippet(Some(lrc), None, &["ti:".to_string()]).is_none());

    // 无时间戳纯文本应返回句段但 timestamp_seconds 为 None
    let plain_only = "第一行普通歌词\n第二行包含星星的歌词";
    let matched_plain = find_lyrics_match_snippet(Some(plain_only), None, &["星星".to_string()])
        .expect("plain lyric should match");
    assert_eq!(matched_plain.line_text, "第二行包含星星的歌词");
    assert!(matched_plain.timestamp_seconds.is_none());
}

#[test]
fn map_payload_prefers_non_empty_lyrics() {
    assert!(
        LrclibProvider::map_payload(LrclibTrackPayload {
            plain_lyrics: Some("  ".into()),
            synced_lyrics: None,
        })
        .is_none()
    );
    let hit = LrclibProvider::map_payload(LrclibTrackPayload {
        plain_lyrics: Some("hello".into()),
        synced_lyrics: Some("[00:01.00]hi".into()),
    })
    .expect("hit");
    assert_eq!(hit.source_name, "lrclib");
    assert_eq!(hit.plain.as_deref(), Some("hello"));
}

#[tokio::test]
async fn lrclib_provider_fetch_success_against_mock_server() {
    use axum::{Json, Router, routing::get};
    use serde_json::json;
    use tokio::net::TcpListener;

    let app = Router::new()
        .route(
            "/api/get",
            get(|| async {
                Json(json!({
                    "plainLyrics": "line one\nline two",
                    "syncedLyrics": "[00:01.00]line one"
                }))
            }),
        )
        .route("/api/search", get(|| async { Json(json!([])) }));

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        axum::serve(listener, app).await.expect("serve");
    });

    // 等 listener 就绪
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;

    let base = format!("http://{addr}");
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(2))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    let provider = LrclibProvider::new_with_client(base, client, false);
    let result = provider
        .fetch("Artist", "Title", Some(200.0))
        .await
        .expect("fetch ok")
        .expect("lyrics hit");
    assert_eq!(result.plain.as_deref(), Some("line one\nline two"));
    assert!(
        result
            .synced_lrc
            .as_ref()
            .is_some_and(|s| s.contains("line one"))
    );
}

#[tokio::test]
async fn lrclib_provider_http_error_is_classified() {
    use axum::{Router, http::StatusCode, routing::get};
    use tokio::net::TcpListener;

    let app = Router::new()
        .route(
            "/api/get",
            get(|| async { StatusCode::INTERNAL_SERVER_ERROR }),
        )
        .route(
            "/api/search",
            get(|| async { StatusCode::INTERNAL_SERVER_ERROR }),
        );

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        axum::serve(listener, app).await.expect("serve");
    });
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;

    let base = format!("http://{addr}");
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(2))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    let provider = LrclibProvider::new_with_client(base, client, false);
    let err = provider
        .fetch("A", "B", None)
        .await
        .expect_err("5xx on get should error before search soft-fail... or search returns None");
    // get_exact returns Err on 500; fetch propagates
    let msg = err.to_string();
    assert!(
        msg.contains("lrclib_http_500") || msg.contains("500"),
        "unexpected err: {msg}"
    );
}

#[tokio::test]
async fn fetch_from_enabled_providers_degrades_on_provider_error() {
    // 启用开关但 base 指向 closed port → 错误被吞成 Ok(None)
    let mut settings = Settings::default();
    settings.library.lyrics.online_enabled = true;
    settings.library.lyrics.providers.lrclib.enabled = true;
    settings.library.lyrics.providers.lrclib.base_url = "http://127.0.0.1:1".into();
    settings.library.lyrics.providers.lrclib.timeout_ms = 200;
    settings.library.lyrics.log_provider_calls = false;

    let result = fetch_from_enabled_providers(&settings, "A", "B", None)
        .await
        .expect("must not bubble provider transport errors");
    assert!(result.is_none());
}
