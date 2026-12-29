use iocraft::prelude::*;

use crate::core::model::player::{NowPlayingSong, PlayerSnapshot};
use crate::core::model::track_content::LyricLine;
use crate::domain::player::audio_engine::{AudioEngineStatus, AudioStreamSpec};
use crate::tui::app::RemoteView;
use crate::tui::client::SearchHit;
use crate::tui::state::{RemoteTab, RemoteTuiState, format_mmss, render_progress_bar};

fn sample_state() -> RemoteTuiState {
    RemoteTuiState {
        tab: RemoteTab::Lyrics,
        player: PlayerSnapshot {
            playback_state: "playing".to_string(),
            position_seconds: Some(65.0),
            volume_percent: 82,
            muted: false,
            queue_index: Some(0),
            queue_len: 2,
            current_song: Some(NowPlayingSong {
                song_id: 1,
                title: "Blue Bird".to_string(),
                duration_seconds: Some(210.0),
            }),
            queue_preview: vec!["Blue Bird".to_string(), "Night Dancer".to_string()],
            ..PlayerSnapshot::default()
        },
        audio: AudioEngineStatus {
            exclusive_mode: true,
            exclusive_active: true,
            source_spec: Some(AudioStreamSpec {
                sample_rate: 96_000,
                channels: 2,
                bit_depth: Some(24),
                codec: "flac".to_string(),
                duration_seconds: Some(210.0),
            }),
            output_sample_rate: Some(96_000),
            output_channels: Some(2),
            ..AudioEngineStatus::default()
        },
        timed_lyrics: vec![
            LyricLine {
                timestamp_seconds: 10.0,
                text: "First verse line".to_string(),
            },
            LyricLine {
                timestamp_seconds: 60.0,
                text: "Chorus peak line".to_string(),
            },
            LyricLine {
                timestamp_seconds: 120.0,
                text: "Final outro line".to_string(),
            },
        ],
        search_hits: vec![
            SearchHit {
                id: 1,
                title: "Blue Bird".to_string(),
                artist: Some("Ikimonogakari".to_string()),
                album: Some("My Song Your Song".to_string()),
            },
            SearchHit {
                id: 2,
                title: "Night Dancer".to_string(),
                artist: Some("imase".to_string()),
                album: Some("BONSAI".to_string()),
            },
        ],
        show_footer_hints: true,
        ..RemoteTuiState::default()
    }
}

#[test]
fn audio_spec_badge_and_synced_lyrics_highlight_match_playback_position() {
    let state = sample_state();
    assert_eq!(state.audio_spec_badge(), "FLAC 24-bit/96kHz · Exclusive");
    assert_eq!(state.active_lyric_index(), Some(1));

    let window = state.visible_lyric_window(3);
    assert_eq!(window.len(), 3);
    assert!(window[1].1);
    assert_eq!(window[1].2, "Chorus peak line");
    assert_eq!(format_mmss(65.0), "01:05");
    assert_eq!(render_progress_bar(105.0, Some(210.0), 10), "━━━━━─────");
}

#[test]
fn fuzzy_search_filters_tracks_by_substring_and_subsequence() {
    let mut state = sample_state();
    state.search_query = "ndcr".to_string();
    let hits = state.filtered_search_hits();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].title, "Night Dancer");
}

#[test]
fn iocraft_remote_view_renders_lyrics_queue_and_search_tabs_cleanly() {
    let mut state = sample_state();
    let lyrics_output = element! { RemoteView(state: state.clone()) }.to_string();
    assert!(lyrics_output.contains("Blue Bird"), "{lyrics_output}");
    assert!(
        lyrics_output.contains("FLAC 24-bit/96kHz · Exclusive"),
        "{lyrics_output}"
    );
    assert!(
        lyrics_output.contains("Chorus peak line"),
        "{lyrics_output}"
    );

    state.tab = RemoteTab::Queue;
    let queue_output = element! { RemoteView(state: state.clone()) }.to_string();
    assert!(queue_output.contains("Night Dancer"), "{queue_output}");

    state.tab = RemoteTab::Search;
    state.search_query = "Blue".to_string();
    let search_output = element! { RemoteView(state: state.clone()) }.to_string();
    assert!(search_output.contains("Ikimonogakari"), "{search_output}");

    let plain = state.render_plain_summary();
    assert!(plain.contains("Melo [playing] Blue Bird"));
    assert!(plain.contains("FLAC 24-bit/96kHz · Exclusive"));
}
