use melo::core::config::settings::{
    LibraryLyricsProvidersSettings, LibraryLyricsSettings, LibrarySettings, LrclibProviderSettings,
    Settings,
};
use melo::domain::library::lyrics::lrclib::LrclibProvider;
use melo::domain::library::lyrics::provider::{
    LyricsProvider, enabled_providers, fetch_from_enabled_providers,
};
use melo::domain::library::lyrics::{
    parse_lyrics_timeline, plain_lyrics_from_raw, timed_lines_from_json, timed_lines_to_json,
};

#[test]
fn lyrics_lrc_offset_and_bilingual_and_multi_timestamp() {
    let raw = r#"[ti:demo]
[offset:-1000]
[00:01.00][00:02.00]chorus
[00:03.00]日本語
[00:03.00]中文
"#;
    let lines = parse_lyrics_timeline(raw);
    assert_eq!(lines.len(), 4);
    assert!((lines[0].timestamp_seconds - 0.0).abs() < 1e-9);
    assert_eq!(lines[0].text, "chorus");
    assert!((lines[1].timestamp_seconds - 1.0).abs() < 1e-9);
    assert_eq!(lines[1].text, "chorus");
    assert_eq!(lines[2].text, "日本語");
    assert_eq!(lines[3].text, "中文");
    assert!((lines[2].timestamp_seconds - lines[3].timestamp_seconds).abs() < 1e-9);

    let plain = plain_lyrics_from_raw(raw);
    assert_eq!(plain, "chorus\n日本語\n中文");

    let json = timed_lines_to_json(&lines).unwrap();
    let restored = timed_lines_from_json(&json).unwrap();
    assert_eq!(restored, lines);
}

#[test]
fn lyrics_online_providers_default_disabled() {
    let settings = Settings::default();
    assert!(enabled_providers(&settings).is_empty());
}

#[tokio::test]
async fn lyrics_online_fetch_noop_when_disabled() {
    let settings = Settings::default();
    let result = fetch_from_enabled_providers(&settings, "Coldplay", "Viva La Vida", Some(242.0))
        .await
        .unwrap();
    assert!(result.is_none());
}

#[test]
fn lyrics_lrclib_provider_can_be_enabled_via_config() {
    let settings = Settings {
        library: LibrarySettings {
            lyrics: LibraryLyricsSettings {
                online_enabled: true,
                log_provider_calls: false,
                providers: LibraryLyricsProvidersSettings {
                    lrclib: LrclibProviderSettings {
                        enabled: true,
                        ..LrclibProviderSettings::default()
                    },
                },
            },
            ..LibrarySettings::default()
        },
        ..Settings::default()
    };
    let providers = enabled_providers(&settings);
    assert_eq!(providers.len(), 1);
    assert_eq!(providers[0].name(), "lrclib");
    let provider = LrclibProvider::from_settings(&settings.library.lyrics.providers.lrclib, false);
    assert_eq!(provider.name(), "lrclib");
}
