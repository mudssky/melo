use super::{
    DesktopSpectrumFrame, NativePlayerInner, NativePlayerState, NativeQueueTrack, NativeRepeatMode,
    infer_ext_from_content_type, infer_ext_from_url,
};

fn sample_tracks() -> Vec<NativeQueueTrack> {
    vec![
        NativeQueueTrack {
            id: 101,
            title: "Track One".to_string(),
            artist: "Artist A".to_string(),
            album: Some("Album X".to_string()),
            duration_seconds: Some(180.0),
            stream_url: "http://127.0.0.1:38123/api/library/songs/101/stream".to_string(),
            bearer_token: None,
            ext_hint: Some("flac".to_string()),
            local_path: None,
        },
        NativeQueueTrack {
            id: 102,
            title: "Track Two".to_string(),
            artist: "Artist B".to_string(),
            album: None,
            duration_seconds: Some(210.0),
            stream_url: "http://127.0.0.1:38123/api/library/songs/102/stream".to_string(),
            bearer_token: Some("secret".to_string()),
            ext_hint: Some("mp3".to_string()),
            local_path: None,
        },
        NativeQueueTrack {
            id: 103,
            title: "Track Three".to_string(),
            artist: "Artist C".to_string(),
            album: Some("Album Z".to_string()),
            duration_seconds: Some(240.0),
            stream_url: "http://127.0.0.1:38123/api/library/songs/103/stream".to_string(),
            bearer_token: None,
            ext_hint: None,
            local_path: None,
        },
    ]
}

#[test]
fn queue_navigation_respects_repeat_modes_off_one_list_shuffle() {
    let mut inner = NativePlayerInner {
        queue: sample_tracks(),
        current_index: Some(0),
        repeat_mode: NativeRepeatMode::Off,
        shuffle_seed: 42,
        ..NativePlayerInner::default()
    };

    // Off 模式：顺序推进到末尾返回 None，上一首在 0 处夹紧
    assert_eq!(inner.prev_index_manual(), Some(0));
    assert_eq!(inner.next_index_on_eof(), Some(1));
    inner.current_index = Some(2);
    assert_eq!(inner.next_index_on_eof(), None);
    assert_eq!(inner.next_index_manual(), None);
    assert_eq!(inner.prev_index_manual(), Some(1));

    // One 模式：EOF 重复当前曲目，手动下一首切至下一曲
    inner.repeat_mode = NativeRepeatMode::One;
    inner.current_index = Some(1);
    assert_eq!(inner.next_index_on_eof(), Some(1));
    assert_eq!(inner.next_index_manual(), Some(2));
    assert_eq!(inner.prev_index_manual(), Some(0));

    // List 模式：首尾环回
    inner.repeat_mode = NativeRepeatMode::List;
    inner.current_index = Some(2);
    assert_eq!(inner.next_index_on_eof(), Some(0));
    assert_eq!(inner.next_index_manual(), Some(0));
    inner.current_index = Some(0);
    assert_eq!(inner.prev_index_manual(), Some(2));

    // Shuffle 模式：多首曲目时不重复当前曲目
    inner.repeat_mode = NativeRepeatMode::Shuffle;
    inner.current_index = Some(1);
    for _ in 0..16 {
        let next = inner.next_index_on_eof().unwrap();
        assert!(next < 3);
        assert_ne!(next, 1);
    }
    let manual_next = inner.next_index_manual().unwrap();
    assert!(manual_next < 3);
    assert_ne!(manual_next, 1);
}

#[test]
fn volume_and_mute_clamping_and_state_snapshots_work() {
    assert_eq!(NativePlayerInner::effective_volume_factor(0, false), 0.0);
    assert_eq!(NativePlayerInner::effective_volume_factor(50, false), 0.5);
    assert_eq!(NativePlayerInner::effective_volume_factor(150, false), 1.0);
    assert_eq!(NativePlayerInner::effective_volume_factor(80, true), 0.0);

    let player = NativePlayerState::new();
    let initial = player.status();
    assert!(!initial.is_playing);
    assert_eq!(initial.current_index, -1);
    assert_eq!(initial.current_track_id, None);
    assert_eq!(initial.queue_len, 0);
    assert_eq!(initial.volume, 82);
    assert!(!initial.muted);
    assert_eq!(initial.repeat_mode, NativeRepeatMode::List);

    // 音量超界夹紧与静音切换
    let vol_snap = player.set_volume(200).unwrap();
    assert_eq!(vol_snap.volume, 100);
    let mute_snap = player.set_mute(true).unwrap();
    assert!(mute_snap.muted);
    let repeat_snap = player.set_repeat(NativeRepeatMode::Shuffle).unwrap();
    assert_eq!(repeat_snap.repeat_mode, NativeRepeatMode::Shuffle);

    // 队列更新、设备/独占配置与归属权释放
    let updated = player.update_queue(sample_tracks(), 1).unwrap();
    assert_eq!(updated.current_index, 1);
    assert_eq!(updated.current_track_id, Some(102));
    assert_eq!(updated.queue_len, 3);
    assert_eq!(updated.duration_seconds, 210.0);
    assert!(player.is_active_owner());

    let dev_snap = player.set_device(Some("USB DAC".to_string())).unwrap();
    assert_eq!(
        dev_snap.audio_status.configured_device.as_deref(),
        Some("USB DAC")
    );
    let excl_snap = player.set_exclusive(true).unwrap();
    assert!(excl_snap.audio_status.exclusive_mode);

    let stopped = player.stop(true).unwrap();
    assert!(!stopped.is_playing);
    assert!(!player.is_active_owner());
}

#[test]
fn infer_ext_helpers_parse_mime_and_urls() {
    assert_eq!(
        infer_ext_from_content_type("audio/flac; charset=binary"),
        Some("flac")
    );
    assert_eq!(infer_ext_from_content_type("audio/mpeg"), Some("mp3"));
    assert_eq!(infer_ext_from_content_type("audio/mp4"), Some("m4a"));
    assert_eq!(infer_ext_from_content_type("audio/ogg"), Some("ogg"));
    assert_eq!(
        infer_ext_from_content_type("application/octet-stream"),
        None
    );

    assert_eq!(
        infer_ext_from_url("http://example.local/audio/test.FLAC?quality=original"),
        Some("flac".to_string())
    );
    assert_eq!(
        infer_ext_from_url("http://127.0.0.1:38123/api/library/songs/1/stream"),
        None
    );
}

#[test]
fn spectrum_stream_defaults_inactive_and_silent_frame_is_valid() {
    let player = NativePlayerState::new();
    assert!(!player.is_spectrum_active());

    let silent = DesktopSpectrumFrame::silent(64);
    assert_eq!(silent.bars.len(), 64);
    assert!(silent.bars.iter().all(|&b| b == 0.0));
    assert_eq!(silent.rms_left, 0.0);
    assert_eq!(silent.rms_right, 0.0);
    assert_eq!(silent.bass_energy, 0.0);
    assert!(!silent.is_playing);

    // 多次显式关闭应幂等且不触发 panic
    player.set_spectrum_active(false);
    assert!(!player.is_spectrum_active());
    player.shutdown();
    assert!(!player.is_spectrum_active());
}
