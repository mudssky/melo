use super::*;

#[test]
fn monitor_and_virtual_loopback_name_detection_covers_cross_platform_patterns() {
    assert!(is_monitor_or_virtual_loopback_name(
        "alsa_output.pci-0000_00_1f.3.analog-stereo.monitor"
    ));
    assert!(is_monitor_or_virtual_loopback_name(
        "Monitor of Built-in Audio"
    ));
    assert!(is_monitor_or_virtual_loopback_name("BlackHole 2ch"));
    assert!(is_monitor_or_virtual_loopback_name("立体声混音 (Realtek)"));
    assert!(!is_monitor_or_virtual_loopback_name("Built-in Microphone"));
}

#[test]
fn early_stop_and_final_match_thresholds_behave_as_designed() {
    let weak = vec![RecognizeMatchItem {
        song_id: 1,
        title: "Weak".into(),
        artist: None,
        album: None,
        duration_seconds: Some(180.0),
        offset_seconds: 10.0,
        confidence: 0.22,
        aligned_votes: 8,
        query_landmarks: 100,
        is_favorite: false,
        rating: 0,
        lyrics_source_kind: "none".into(),
    }];
    assert!(!should_early_stop(&weak));
    assert!(has_final_match(&weak));

    let strong = vec![RecognizeMatchItem {
        confidence: 0.62,
        aligned_votes: 28,
        ..weak[0].clone()
    }];
    assert!(should_early_stop(&strong));
    assert!(has_final_match(&strong));
}
