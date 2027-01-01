use melo_audio_engine::AudioOutputDeviceInfo;

use crate::config::{
    AutoCacheMode, DesktopPrefs, OfflineCacheFormat, OfflineCacheQuality, RemoteServerProfile,
};

use super::{
    DEVICE_RECOVERY_BACKOFF_MS, DesktopSpectrumFrame, DeviceRecoveryPlan, NativePlayerInner,
    NativePlayerState, NativeQueueTrack, NativeRepeatMode, build_native_media_metadata_payload,
    infer_ext_from_content_type, infer_ext_from_url, resolve_device_recovery_plan,
    resolve_stream_cache_plan,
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
            profile_id: None,
            audio_hash: None,
            artwork_url: None,
            lyrics_url: None,
            cache_quality: None,
            cache_format: None,
            auto_cache_on_play: None,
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
            profile_id: None,
            audio_hash: None,
            artwork_url: None,
            lyrics_url: None,
            cache_quality: None,
            cache_format: None,
            auto_cache_on_play: None,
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
            profile_id: None,
            audio_hash: None,
            artwork_url: None,
            lyrics_url: None,
            cache_quality: None,
            cache_format: None,
            auto_cache_on_play: None,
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
fn resolve_stream_cache_plan_respects_auto_manual_off_and_track_overrides() {
    let mut track = sample_tracks().remove(0);
    let mut prefs = DesktopPrefs::default();

    // 本地模式无 profile_id 不触发远端边播边存
    assert!(resolve_stream_cache_plan(&track, &prefs).is_none());

    prefs.remote_profiles.push(RemoteServerProfile {
        id: "srv-nas".to_string(),
        name: "NAS".to_string(),
        base_url: "http://nas.local".to_string(),
        token: String::new(),
        cache_quality: OfflineCacheQuality::High,
        cache_format: OfflineCacheFormat::M4a,
        max_auto_cache_bytes: 512 * 1024 * 1024,
        auto_cache_mode: AutoCacheMode::Auto,
    });
    track.profile_id = Some("srv-nas".to_string());

    let plan = resolve_stream_cache_plan(&track, &prefs).expect("auto mode should cache");
    assert_eq!(plan.profile_id, "srv-nas");
    assert_eq!(plan.quality, OfflineCacheQuality::High);
    assert_eq!(plan.format, OfflineCacheFormat::M4a);
    assert_eq!(plan.max_auto_cache_bytes, 512 * 1024 * 1024);

    // 单曲显式覆盖音质/格式
    track.cache_quality = Some(OfflineCacheQuality::Original);
    track.cache_format = Some(OfflineCacheFormat::Original);
    let override_plan = resolve_stream_cache_plan(&track, &prefs).expect("override plan");
    assert_eq!(override_plan.quality, OfflineCacheQuality::Original);
    assert_eq!(override_plan.format, OfflineCacheFormat::Original);

    // 单曲显式关闭 auto_cache_on_play
    track.auto_cache_on_play = Some(false);
    assert!(resolve_stream_cache_plan(&track, &prefs).is_none());
    track.auto_cache_on_play = None;

    // Profile 切为 Manual 或 Off 时不自动边播边存
    prefs.remote_profiles[0].auto_cache_mode = AutoCacheMode::Manual;
    assert!(resolve_stream_cache_plan(&track, &prefs).is_none());
    prefs.remote_profiles[0].auto_cache_mode = AutoCacheMode::Off;
    assert!(resolve_stream_cache_plan(&track, &prefs).is_none());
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

#[test]
fn resolve_device_recovery_plan_handles_backoff_fallback_and_exhaustion() {
    let builtin = AudioOutputDeviceInfo {
        id: "dev-builtin".to_string(),
        name: "Built-in Output".to_string(),
        is_default: true,
        supported_sample_rates: vec![44_100, 48_000],
    };
    let usb_dac = AudioOutputDeviceInfo {
        id: "dev-dac".to_string(),
        name: "USB DAC".to_string(),
        is_default: false,
        supported_sample_rates: vec![44_100, 48_000, 96_000],
    };

    // 1. 配置设备仍在列表内 -> 保留原设备并按第 1 轮退避（300ms）重连
    assert_eq!(
        resolve_device_recovery_plan(0, Some("USB DAC"), &[builtin.clone(), usb_dac.clone()]),
        DeviceRecoveryPlan::Reconnect {
            backoff_ms: DEVICE_RECOVERY_BACKOFF_MS[0],
            target_device: Some("USB DAC".to_string()),
            fallback_to_default: false,
        }
    );

    // 2. 配置设备已拔出 -> 自动回退至系统默认设备（None），退避 300ms
    assert_eq!(
        resolve_device_recovery_plan(0, Some("USB DAC"), std::slice::from_ref(&builtin)),
        DeviceRecoveryPlan::Reconnect {
            backoff_ms: DEVICE_RECOVERY_BACKOFF_MS[0],
            target_device: None,
            fallback_to_default: true,
        }
    );

    // 3. 系统默认设备在第 2 轮恢复 -> 退避 800ms，不标记回退
    assert_eq!(
        resolve_device_recovery_plan(1, None, std::slice::from_ref(&builtin)),
        DeviceRecoveryPlan::Reconnect {
            backoff_ms: DEVICE_RECOVERY_BACKOFF_MS[1],
            target_device: None,
            fallback_to_default: false,
        }
    );

    // 4. 所有设备暂时消失：第 1 轮可继续等待重试，第 2 轮不可继续
    assert_eq!(
        resolve_device_recovery_plan(0, None, &[]),
        DeviceRecoveryPlan::NoDeviceAvailable {
            backoff_ms: 300,
            can_retry: true,
        }
    );
    assert_eq!(
        resolve_device_recovery_plan(1, None, &[]),
        DeviceRecoveryPlan::NoDeviceAvailable {
            backoff_ms: 800,
            can_retry: false,
        }
    );

    // 5. 超出最大重试次数 -> Exhausted
    assert_eq!(
        resolve_device_recovery_plan(2, None, &[builtin]),
        DeviceRecoveryPlan::Exhausted
    );
}

#[test]
fn build_native_media_metadata_payload_derives_cover_and_handles_stopped_state() {
    let tracks = sample_tracks();
    let player = NativePlayerState::new();
    let mut snap = player.update_queue(tracks.clone(), 0).unwrap();
    snap.is_playing = true;
    snap.position_seconds = 42.5;
    snap.duration_seconds = 180.0;

    // 未显式提供 artwork_url 时自动从 stream_url 同源推算封面地址
    let playing = build_native_media_metadata_payload(Some(&tracks[0]), &snap, false);
    assert_eq!(playing.title.as_deref(), Some("Track One"));
    assert_eq!(playing.artist.as_deref(), Some("Artist A"));
    assert_eq!(playing.album.as_deref(), Some("Album X"));
    assert_eq!(
        playing.cover_url.as_deref(),
        Some("http://127.0.0.1:38123/api/library/songs/101/artwork")
    );
    assert!(playing.is_playing);
    assert_eq!(playing.position_seconds, Some(42.5));
    assert_eq!(playing.duration_seconds, Some(180.0));

    // 显式提供 artwork_url 时优先使用
    let mut with_art = tracks[0].clone();
    with_art.artwork_url = Some("https://melo.example/custom-art/101".to_string());
    let custom = build_native_media_metadata_payload(Some(&with_art), &snap, false);
    assert_eq!(
        custom.cover_url.as_deref(),
        Some("https://melo.example/custom-art/101")
    );

    // 停止态清空 title 以便 souvlaki 切换为 MediaPlayback::Stopped
    let stopped = build_native_media_metadata_payload(Some(&tracks[0]), &snap, true);
    assert_eq!(stopped.title, None);
    assert!(!stopped.is_playing);
    assert_eq!(stopped.position_seconds, None);
}
