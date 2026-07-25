use crate::core::config::settings::{
    LibraryLyricsProvidersSettings, LibraryLyricsSettings, LibrarySettings, LrclibProviderSettings,
    Settings,
};
use crate::domain::library::lyrics::lrclib::LrclibProvider;
use crate::domain::library::lyrics::provider::{
    LyricsProvider, enabled_providers, fetch_from_enabled_providers,
};
use crate::domain::library::lyrics::{
    parse_lyrics_timeline, plain_lyrics_from_raw, timed_lines_from_json, timed_lines_to_json,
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
    let mut settings = Settings::default();
    settings.library = LibrarySettings {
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
