use tempfile::TempDir;

use crate::config::{OfflineCacheFormat, OfflineCacheQuality};

use super::{CacheTrackRequest, OfflineCacheManager, OfflinePlayEvent, build_cache_key};

fn sample_req(song_id: i64, hash: &str, title: &str, pinned: bool) -> CacheTrackRequest {
    CacheTrackRequest {
        profile_id: "home-nas".to_string(),
        song_id,
        audio_hash: Some(hash.to_string()),
        title: title.to_string(),
        artist: "周杰伦".to_string(),
        album: Some("叶惠美".to_string()),
        duration_seconds: Some(240.0),
        source_format: Some("flac".to_string()),
        pinned,
    }
}

#[test]
fn three_piece_cache_deduplicates_artwork_and_protects_pinned_from_auto_lru() {
    let tmp = TempDir::new().expect("tempdir");
    let mgr = OfflineCacheManager::new_at(tmp.path().join("profiles"));
    let shared_cover = b"same-album-cover-bytes-123456";

    // 1. 存入一首固定离线曲目（100 字节），再存两首自动缓存曲目（各 80 字节），上限设为 100 字节
    let pinned_entry = mgr
        .store_cached_track(
            "home-nas",
            100,
            &sample_req(1, "hash-pinned", "晴天", true),
            OfflineCacheQuality::Original,
            OfflineCacheFormat::Original,
            "flac",
            &[1u8; 100],
            Some(("jpg", shared_cover)),
            Some(("ttml", "<tt>lyrics</tt>")),
        )
        .expect("store pinned");
    assert!(pinned_entry.pinned);

    let auto1 = mgr
        .store_cached_track(
            "home-nas",
            100,
            &sample_req(2, "hash-auto-1", "东风破", false),
            OfflineCacheQuality::High,
            OfflineCacheFormat::M4a,
            "m4a",
            &[2u8; 80],
            Some(("jpg", shared_cover)),
            Some(("lrc", "[00:00.00]一盏离愁")),
        )
        .expect("store auto1");
    std::thread::sleep(std::time::Duration::from_millis(5));
    let auto2 = mgr
        .store_cached_track(
            "home-nas",
            100,
            &sample_req(3, "hash-auto-2", "以父之名", false),
            OfflineCacheQuality::High,
            OfflineCacheFormat::M4a,
            "m4a",
            &[3u8; 80],
            Some(("jpg", shared_cover)),
            None,
        )
        .expect("store auto2");

    // Auto LRU 上限 100 字节：auto1（旧，80B）被淘汰，auto2（新，80B）与 pinned（受保护，100B）均保留
    let tracks = mgr.list_tracks("home-nas");
    let keys: Vec<&str> = tracks.iter().map(|t| t.cache_key.as_str()).collect();
    assert!(keys.contains(&pinned_entry.cache_key.as_str()));
    assert!(keys.contains(&auto2.cache_key.as_str()));
    assert!(!keys.contains(&auto1.cache_key.as_str()));

    // 封面按内容哈希去重，目录里仅存 1 份
    let art_files: Vec<_> = std::fs::read_dir(mgr.profile_dir("home-nas").join("artwork"))
        .expect("read artwork dir")
        .flatten()
        .collect();
    assert_eq!(art_files.len(), 1);

    // 2. 导出可读副本到指定目录，不污染内部缓存池
    let export_dir = tmp.path().join("exported");
    let exported_audio = mgr
        .export_readable_copy("home-nas", &pinned_entry.cache_key, &export_dir)
        .expect("export readable copy");
    assert!(exported_audio.ends_with("周杰伦 - 晴天.flac"));
    assert!(export_dir.join("周杰伦 - 晴天.ttml").is_file());

    // 3. 清理自动缓存：auto2 被清除，pinned 仍然安然无恙
    let removed = mgr.clear_auto_cache("home-nas").expect("clear auto");
    assert_eq!(removed, 1);
    let summary = mgr.summary("home-nas", 100);
    assert_eq!(summary.pinned_tracks, 1);
    assert_eq!(summary.auto_tracks, 0);
    assert_eq!(summary.pinned_bytes, 100);
}

#[test]
fn cache_key_and_offline_play_event_queue_deduplicate_cleanly() {
    assert_eq!(
        build_cache_key("abc123", OfflineCacheQuality::High, OfflineCacheFormat::M4a),
        "abc123_high_m4a"
    );

    let tmp = TempDir::new().expect("tempdir");
    let mgr = OfflineCacheManager::new_at(tmp.path().join("profiles"));
    let evt = OfflinePlayEvent {
        client_event_id: "evt-uuid-1".to_string(),
        song_id: Some(42),
        audio_hash: Some("abc123".to_string()),
        context_kind: Some("playlist".to_string()),
        context_key: Some("playlist:commute".to_string()),
        context_label: Some("歌单 · 通勤".to_string()),
        device_id: Some("dev-mac".to_string()),
        device_default_name: Some("Melo Desktop".to_string()),
        platform: Some("macOS".to_string()),
        stream_quality: Some("high".to_string()),
        started_at: None,
        ended_at: None,
        listened_seconds: 120.0,
        track_duration_seconds: Some(200.0),
        naturally_ended: false,
    };

    assert_eq!(mgr.enqueue_play_event("home-nas", evt.clone()).unwrap(), 1);
    // 重复相同 client_event_id 不重复入队
    assert_eq!(mgr.enqueue_play_event("home-nas", evt).unwrap(), 1);
}
