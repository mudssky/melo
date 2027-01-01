use tempfile::TempDir;

use crate::config::{OfflineCacheFormat, OfflineCacheQuality};

use super::{
    CacheTrackRequest, MigrateOfflineCacheRequest, OfflineCacheManager, OfflineMigrationMode,
    OfflineMigrationScope, OfflinePlayEvent, build_cache_key, is_entry_lossless,
};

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

#[test]
fn find_cached_audio_verifies_disk_existence_and_touches_lru_timestamp() {
    let tmp = TempDir::new().expect("tempdir");
    let mgr = OfflineCacheManager::new_at(tmp.path().join("profiles"));

    // 存入两首自动缓存曲目，总大小 160B，上限 180B
    let older = mgr
        .store_cached_track(
            "home-nas",
            180,
            &sample_req(10, "hash-10", "晴天", false),
            OfflineCacheQuality::Original,
            OfflineCacheFormat::Original,
            "flac",
            &[10u8; 80],
            None,
            None,
        )
        .expect("store older");
    std::thread::sleep(std::time::Duration::from_millis(5));
    let newer = mgr
        .store_cached_track(
            "home-nas",
            180,
            &sample_req(11, "hash-11", "七里香", false),
            OfflineCacheQuality::High,
            OfflineCacheFormat::M4a,
            "m4a",
            &[11u8; 80],
            None,
            None,
        )
        .expect("store newer");

    // 命中 older（song_id=10）：应刷新 last_accessed_ms，使其在 LRU 中比 newer 更新
    let hit = mgr
        .find_cached_audio("home-nas", 10)
        .expect("should hit cached song 10");
    assert_eq!(hit.cache_key, older.cache_key);
    assert!(hit.last_accessed_ms > older.last_accessed_ms);

    // 再存入第三首 80B 曲目触发 LRU（上限 180B -> 需淘汰 1 首最久未访问）：newer 应被淘汰，刚命中的 older 保留
    mgr.store_cached_track(
        "home-nas",
        180,
        &sample_req(12, "hash-12", "夜曲", false),
        OfflineCacheQuality::Original,
        OfflineCacheFormat::Original,
        "flac",
        &[12u8; 80],
        None,
        None,
    )
    .expect("store third");

    assert!(mgr.find_cached_audio("home-nas", 10).is_some());
    assert!(mgr.find_cached_audio("home-nas", 12).is_some());
    assert!(mgr.find_cached_audio("home-nas", 11).is_none());
    assert_ne!(newer.song_id, 10);

    // 若磁盘音频文件被外部删除，find_cached_audio 必须返回 None，不返回悬空条目
    let audio_path = mgr.entry_audio_path("home-nas", &hit);
    std::fs::remove_file(&audio_path).expect("delete cached file externally");
    assert!(mgr.find_cached_audio("home-nas", 10).is_none());
}

#[test]
fn staged_stream_commits_atomically_on_complete_and_cleans_up_on_abort() {
    let tmp = TempDir::new().expect("tempdir");
    let mgr = OfflineCacheManager::new_at(tmp.path().join("profiles"));

    // 1. 中断场景：写入部分数据后直接 Drop（不调用 commit）-> .part 被清理，索引保持空
    let aborted_part_path = {
        let mut staged = mgr.begin_staged_audio("home-nas").expect("begin staged");
        staged.write_chunk(b"partial-audio-data").expect("write");
        let p = staged.path().to_path_buf();
        assert!(p.is_file());
        p
    };
    assert!(
        !aborted_part_path.exists(),
        "aborted .part file must be removed on drop"
    );
    assert!(mgr.list_tracks("home-nas").is_empty());

    // 2. 完整 EOF 场景：写入多段分片并调用 commit_staged_audio -> 原子落盘进 Auto LRU，可命中
    let mut staged = mgr.begin_staged_audio("home-nas").expect("begin staged 2");
    staged.write_chunk(b"fLaC-header-").expect("chunk 1");
    staged.write_chunk(b"pcm-payload-123456").expect("chunk 2");
    let part_path = staged.path().to_path_buf();
    let entry = mgr
        .commit_staged_audio(
            "home-nas",
            1024 * 1024,
            &sample_req(77, "stream-hash-77", "稻香", false),
            OfflineCacheQuality::Original,
            OfflineCacheFormat::Original,
            "flac",
            staged,
            Some(("png", b"png-cover-bytes")),
            Some(("lrc", "[00:01.00]对这个世界如果你有太多的抱怨")),
        )
        .expect("commit staged audio");

    assert!(!part_path.exists(), "staged .part should be renamed away");
    assert!(!entry.pinned);
    assert!(is_entry_lossless(&entry));
    assert_eq!(entry.audio_bytes, 30);

    let (hit, full_path) = mgr
        .find_cached_audio_with_path("home-nas", 77, Some(OfflineCacheQuality::Original))
        .expect("committed stream should be hittable");
    assert_eq!(hit.song_id, 77);
    assert_eq!(
        std::fs::read(&full_path).expect("read committed audio"),
        b"fLaC-header-pcm-payload-123456"
    );
}

#[test]
fn migrate_cache_supports_scope_modes_collision_safety_sanitization_and_quality_counts() {
    let tmp = TempDir::new().expect("tempdir");
    let mgr = OfflineCacheManager::new_at(tmp.path().join("profiles"));

    // Pinned 无损原档（含危险路径字符测试路径清洗）
    let mut req_pinned_lossless = sample_req(1, "h-lossless", "../../晴天:Live?", true);
    req_pinned_lossless.artist = "../周杰伦/Jay".to_string();
    req_pinned_lossless.album = Some("..\\叶惠美*".to_string());
    mgr.store_cached_track(
        "home-nas",
        10_000,
        &req_pinned_lossless,
        OfflineCacheQuality::Original,
        OfflineCacheFormat::Original,
        "flac",
        b"lossless-flac-bytes-1",
        Some(("jpg", b"cover-bytes-1")),
        Some(("lrc", "[00:00.00]故事的小黄花")),
    )
    .expect("store pinned lossless");

    // 同目录重名碰撞测试：不同 song_id / 不同内容，但清洗后同艺人/专辑/标题
    let mut req_collision = sample_req(2, "h-collision", "../../晴天*Live?", true);
    req_collision.artist = "../周杰伦/Jay".to_string();
    req_collision.album = Some("..\\叶惠美*".to_string());
    mgr.store_cached_track(
        "home-nas",
        10_000,
        &req_collision,
        OfflineCacheQuality::Original,
        OfflineCacheFormat::Original,
        "flac",
        b"lossless-flac-bytes-2-different",
        Some(("jpg", b"cover-bytes-1")),
        Some(("lrc", "[00:00.00]第二版本")),
    )
    .expect("store collision track");

    // Auto LRU 转码副本（未固定）
    let req_auto_transcoded = sample_req(3, "h-transcoded", "七里香", false);
    mgr.store_cached_track(
        "home-nas",
        10_000,
        &req_auto_transcoded,
        OfflineCacheQuality::High,
        OfflineCacheFormat::M4a,
        "m4a",
        b"aac-m4a-transcoded-bytes",
        Some(("png", b"cover-bytes-2")),
        Some(("ttml", "<tt>七里香</tt>")),
    )
    .expect("store auto transcoded");

    // 1. Copy + PinnedOnly：仅迁移 2 首固定无损曲目，自动缓存跳过；路径不穿越且重名不覆盖
    let copy_dir = tmp.path().join("local-copy");
    let copy_report = mgr
        .migrate_cache_to_local(&MigrateOfflineCacheRequest {
            profile_id: Some("home-nas".to_string()),
            scope: OfflineMigrationScope::PinnedOnly,
            mode: OfflineMigrationMode::Copy,
            target_dir: copy_dir.to_string_lossy().into_owned(),
            prefer_original_when_online: false,
        })
        .expect("migrate copy pinned");
    assert_eq!(copy_report.migrated_count, 2);
    assert_eq!(copy_report.skipped_count, 0);
    assert_eq!(copy_report.failed_count, 0);
    assert_eq!(copy_report.lossless_count, 2);
    assert_eq!(copy_report.transcoded_count, 0);
    assert!(copy_report.errors.is_empty());

    // 校验所有落盘文件都在 copy_dir 内（无路径穿越），且包含 2 个 .flac、2 个 .lrc 与 1 个 cover.jpg
    let mut flac_files = Vec::new();
    let mut lrc_files = Vec::new();
    let mut cover_files = Vec::new();
    for entry in walk_files(&copy_dir) {
        assert!(entry.starts_with(&copy_dir));
        match entry.extension().and_then(|s| s.to_str()) {
            Some("flac") => flac_files.push(entry),
            Some("lrc") => lrc_files.push(entry),
            Some("jpg") => cover_files.push(entry),
            _ => {}
        }
    }
    assert_eq!(flac_files.len(), 2);
    assert_eq!(lrc_files.len(), 2);
    assert_eq!(cover_files.len(), 1);
    assert!(
        flac_files
            .iter()
            .any(|p| p.to_string_lossy().contains("(2).flac")),
        "collision file should get (2) suffix"
    );

    // 2. Hardlink + AllCached：3 首全部迁移（2 无损 + 1 转码），且缓存池条目保持 3 首不动
    let hardlink_dir = tmp.path().join("local-hardlink");
    let hl_report = mgr
        .migrate_cache_to_local(&MigrateOfflineCacheRequest {
            profile_id: Some("home-nas".to_string()),
            scope: OfflineMigrationScope::AllCached,
            mode: OfflineMigrationMode::Hardlink,
            target_dir: hardlink_dir.to_string_lossy().into_owned(),
            prefer_original_when_online: false,
        })
        .expect("migrate hardlink all");
    assert_eq!(hl_report.migrated_count, 3);
    assert_eq!(hl_report.lossless_count, 2);
    assert_eq!(hl_report.transcoded_count, 1);
    assert_eq!(mgr.list_tracks("home-nas").len(), 3);

    // 再次对同一目录执行非冲突曲目（七里香）幂等迁移应跳过已存在的相同内容文件
    let rerun_report = mgr
        .migrate_cache_to_local(&MigrateOfflineCacheRequest {
            profile_id: Some("home-nas".to_string()),
            scope: OfflineMigrationScope::AllCached,
            mode: OfflineMigrationMode::Copy,
            target_dir: hardlink_dir.to_string_lossy().into_owned(),
            prefer_original_when_online: false,
        })
        .expect("migrate rerun");
    assert!(rerun_report.skipped_count >= 2);

    // 3. Move + AllCached + profile_id=None（多档案全量迁移）：迁移后原缓存池清空且孤立资源回收
    let move_dir = tmp.path().join("local-move");
    let move_report = mgr
        .migrate_cache_to_local(&MigrateOfflineCacheRequest {
            profile_id: None,
            scope: OfflineMigrationScope::AllCached,
            mode: OfflineMigrationMode::Move,
            target_dir: move_dir.to_string_lossy().into_owned(),
            prefer_original_when_online: false,
        })
        .expect("migrate move all");
    assert_eq!(move_report.migrated_count, 3);
    assert_eq!(move_report.lossless_count, 2);
    assert_eq!(move_report.transcoded_count, 1);
    assert!(mgr.list_tracks("home-nas").is_empty());
    let summary_after_move = mgr.summary("home-nas", 10_000);
    assert_eq!(summary_after_move.total_tracks, 0);
    assert_eq!(summary_after_move.artwork_bytes, 0);
    assert_eq!(summary_after_move.lyrics_bytes, 0);
}

fn walk_files(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            out.extend(walk_files(&p));
        } else if p.is_file() {
            out.push(p);
        }
    }
    out
}
