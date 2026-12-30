use std::path::Path;
use std::sync::Arc;

use tempfile::tempdir;

use crate::core::config::settings::{LibraryRootConfig, Settings};
use crate::core::db::bootstrap::DatabaseBootstrap;
use crate::core::error::{MeloError, MeloResult};
use crate::domain::library::metadata::{LyricsSourceKind, MetadataReader, SongMetadata};
use crate::domain::library::scanner::{LibraryScanManager, ScanJobStatus, ScanMode, ScanOptions};
use crate::domain::library::service::LibraryService;

/// 测试用元数据读取器：对包含 `corrupt` 的文件名返回错误，其余返回基础标题元数据。
struct SelectiveFaultReader;

impl MetadataReader for SelectiveFaultReader {
    fn read(&self, path: &Path) -> MeloResult<SongMetadata> {
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("unknown");
        if name.contains("corrupt") {
            return Err(MeloError::Message("corrupt_audio_header".to_string()));
        }
        Ok(SongMetadata {
            title: name.to_string(),
            artist: Some("Test Artist".to_string()),
            album: Some("Test Album".to_string()),
            album_artist: None,
            year: None,
            track_no: None,
            disc_no: None,
            duration_seconds: Some(180.0),
            genre: None,
            lyrics: None,
            lyrics_source_kind: LyricsSourceKind::None,
            lyrics_format: None,
            embedded_artwork: None,
            format: Some("flac".to_string()),
            bitrate: None,
            sample_rate: Some(44100),
            bit_depth: Some(16),
            channels: Some(2),
            acoustid_id: None,
            acoustid_fingerprint: None,
            ..Default::default()
        })
    }
}

#[tokio::test]
async fn incremental_scan_skips_unchanged_isolates_errors_and_prunes_deleted() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("melo.db");
    let music_dir = dir.path().join("music");
    std::fs::create_dir_all(&music_dir).unwrap();

    let song_a = music_dir.join("01-hello.flac");
    let song_b = music_dir.join("02-world.mp3");
    let song_bad = music_dir.join("03-corrupt.flac");
    std::fs::write(&song_a, b"fake-flac-a").unwrap();
    std::fs::write(&song_b, b"fake-mp3-b").unwrap();
    std::fs::write(&song_bad, b"broken").unwrap();

    let settings = Settings::for_test(db_path);
    DatabaseBootstrap::new(&settings).init().await.unwrap();
    let library = LibraryService::new(settings.clone(), Arc::new(SelectiveFaultReader));
    library
        .repository()
        .upsert_library_root(music_dir.to_str().unwrap(), Some("主库"), true, true, false)
        .await
        .unwrap();

    let manager = LibraryScanManager::new();

    // 首次扫描：2 首新增 + 1 首损坏被隔离（不中断全局）
    let first = manager
        .run_scan_and_wait(
            library.clone(),
            None,
            vec![music_dir.clone()],
            ScanOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(first.status, ScanJobStatus::Completed);
    assert_eq!(first.added_count, 2);
    assert_eq!(first.error_count, 1);
    assert_eq!(first.errors.len(), 1);
    assert_eq!(library.list_songs().await.unwrap().len(), 2);

    // 删除损坏文件与 song_b，再跑增量扫描：song_a 应命中指纹跳过，song_b 应被 Prune 清理
    std::fs::remove_file(&song_bad).unwrap();
    std::fs::remove_file(&song_b).unwrap();
    let second = manager
        .run_scan_and_wait(
            library.clone(),
            None,
            vec![music_dir.clone()],
            ScanOptions {
                mode: ScanMode::Incremental,
                prune_missing: true,
                concurrency: 2,
            },
        )
        .await
        .unwrap();
    assert_eq!(second.status, ScanJobStatus::Completed);
    assert_eq!(second.skipped_count, 1);
    assert_eq!(second.pruned_count, 1);
    assert_eq!(second.error_count, 0);
    assert_eq!(library.list_songs().await.unwrap().len(), 1);

    // 强制全量重扫：song_a 应走 updated 路径而非 skipped
    let third = manager
        .run_scan_and_wait(
            library.clone(),
            None,
            vec![music_dir.clone()],
            ScanOptions {
                mode: ScanMode::Full,
                prune_missing: true,
                concurrency: 2,
            },
        )
        .await
        .unwrap();
    assert_eq!(third.updated_count, 1);
    assert_eq!(third.skipped_count, 0);

    // 掉盘保护测试：清空目录后再次扫描，已存在歌曲索引应受到保护不被误清空
    std::fs::remove_file(&song_a).unwrap();
    let empty_guard = manager
        .run_scan_and_wait(
            library.clone(),
            None,
            vec![music_dir.clone()],
            ScanOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(empty_guard.pruned_count, 0);
    assert!(
        empty_guard
            .warnings
            .iter()
            .any(|w| w.contains("root_empty_mountpoint_prune_skipped"))
    );
    assert_eq!(library.list_songs().await.unwrap().len(), 1);

    // 验证配置同步与单目录只读保护命中
    library
        .repository()
        .sync_config_library_roots(&[LibraryRootConfig {
            path: music_dir.to_string_lossy().into_owned(),
            name: Some("配置主库".to_string()),
            read_only: true,
        }])
        .await
        .unwrap();
    assert!(
        library
            .repository()
            .is_path_under_read_only_root(&song_a)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn missing_submount_and_non_audio_root_do_not_prune() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("library");
    let child = root.join("disk");
    std::fs::create_dir_all(&child).unwrap();
    let settings = Settings::for_test(tmp.path().join("db"));
    DatabaseBootstrap::new(&settings).init().await.unwrap();
    let service = LibraryService::new(settings, Arc::new(SelectiveFaultReader));
    for name in [
        "disk/a.mp3",
        "b.mp3",
        "c.mp3",
        ".x.melo-tmp-abc.mp3",
        ".melo-import-x.mp3",
    ] {
        std::fs::write(root.join(name), b"x").unwrap();
    }
    let manager = LibraryScanManager::new();
    let scan = || {
        manager.run_scan_and_wait(
            service.clone(),
            None,
            vec![root.clone()],
            ScanOptions::default(),
        )
    };
    assert_eq!(scan().await.unwrap().added_count, 3);
    std::fs::remove_file(child.join("a.mp3")).unwrap();
    let lost = scan().await.unwrap();
    assert_eq!(lost.pruned_count, 0);
    assert!(!lost.warnings.is_empty());
    for name in ["b.mp3", "c.mp3"] {
        std::fs::remove_file(root.join(name)).unwrap();
    }
    std::fs::write(root.join("readme.txt"), b"unmounted").unwrap();
    assert_eq!(scan().await.unwrap().pruned_count, 0);
    assert_eq!(service.list_songs().await.unwrap().len(), 3);
}

#[tokio::test]
async fn move_and_folder_rename_preserve_song_ids_and_playlist_links() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("melo.db");
    let music_dir = dir.path().join("music");
    let folder_a = music_dir.join("VocaloidCN");
    let folder_b = music_dir.join("AnimeSongs");
    std::fs::create_dir_all(&folder_a).unwrap();
    std::fs::create_dir_all(&folder_b).unwrap();

    let song_1_old = folder_a.join("song1.mp3");
    let song_2_old = folder_b.join("song2.mp3");
    std::fs::write(&song_1_old, b"unique-audio-payload-song-one-111111").unwrap();
    std::fs::write(&song_2_old, b"unique-audio-payload-song-two-222222").unwrap();

    let settings = Settings::for_test(db_path);
    DatabaseBootstrap::new(&settings).init().await.unwrap();
    let library = LibraryService::new(settings.clone(), Arc::new(SelectiveFaultReader));
    let root_record = library
        .repository()
        .upsert_library_root(music_dir.to_str().unwrap(), Some("曲库"), true, true, false)
        .await
        .unwrap();

    let manager = LibraryScanManager::new();
    let first = manager
        .run_scan_and_wait(
            library.clone(),
            None,
            vec![music_dir.clone()],
            ScanOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(first.added_count, 2);

    let songs_before = library.list_songs().await.unwrap();
    let song1_id = songs_before.iter().find(|s| s.title == "song1").unwrap().id;
    let song2_id = songs_before.iter().find(|s| s.title == "song2").unwrap().id;

    // 1. 绑定歌单记录，验证挪目录与改文件夹名后 song_id 与歌单外键完全保留
    let playlists = crate::domain::playlist::service::PlaylistService::new(settings.clone());
    playlists.create_static("最爱歌单", None).await.unwrap();
    playlists
        .add_songs("最爱歌单", &[song1_id, song2_id])
        .await
        .unwrap();

    // 2. 移动单曲并改名 + 整个文件夹改名
    let moved_dir = music_dir.join("Singer/LuoTianyi");
    std::fs::create_dir_all(&moved_dir).unwrap();
    let song_1_new = moved_dir.join("song1-renamed.mp3");
    std::fs::rename(&song_1_old, &song_1_new).unwrap();
    let folder_b_renamed = music_dir.join("AnimeRenamed");
    std::fs::rename(&folder_b, &folder_b_renamed).unwrap();
    let song_2_new = folder_b_renamed.join("song2.mp3");

    let second = manager
        .run_scan_and_wait(
            library.clone(),
            None,
            vec![music_dir.clone()],
            ScanOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(second.status, ScanJobStatus::Completed);
    assert_eq!(second.moved_count, 2);
    assert_eq!(second.added_count, 0);
    assert_eq!(second.pruned_count, 0);
    assert!(second.warnings.is_empty(), "warnings={:?}", second.warnings);

    // 验证原 song_id 与路径、relative_path、歌单条目全部完好
    let t1 = library
        .repository()
        .track_content(song1_id)
        .await
        .unwrap()
        .unwrap();
    let t2 = library
        .repository()
        .track_content(song2_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(Path::new(&t1.path), song_1_new.as_path());
    assert_eq!(Path::new(&t2.path), song_2_new.as_path());

    let fps = library
        .repository()
        .list_song_fingerprints_under_root(&music_dir)
        .await
        .unwrap();
    let fp1 = fps.get(&song_1_new.to_string_lossy().into_owned()).unwrap();
    assert_eq!(fp1.root_id, Some(root_record.id));
    assert_eq!(
        fp1.relative_path.as_deref(),
        Some("Singer/LuoTianyi/song1-renamed.mp3")
    );
    assert!(fp1.audio_hash.is_some());

    let pl_songs = playlists.preview("最爱歌单").await.unwrap();
    let pl_song_ids: Vec<i64> = pl_songs.iter().map(|it| it.id).collect();
    assert_eq!(pl_song_ids, vec![song1_id, song2_id]);
}

#[tokio::test]
async fn root_relocation_rewrites_song_paths_without_changing_song_ids() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("melo.db");
    let old_root = dir.path().join("old_music");
    let sub = old_root.join("ChineseSongs");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(sub.join("a.mp3"), b"payload-a-12345").unwrap();
    std::fs::write(sub.join("b.mp3"), b"payload-b-67890").unwrap();

    let settings = Settings::for_test(db_path);
    DatabaseBootstrap::new(&settings).init().await.unwrap();
    let library = LibraryService::new(settings.clone(), Arc::new(SelectiveFaultReader));
    let root = library
        .repository()
        .upsert_library_root(old_root.to_str().unwrap(), Some("旧盘"), true, true, false)
        .await
        .unwrap();

    let manager = LibraryScanManager::new();
    let first = manager
        .run_scan_and_wait(
            library.clone(),
            None,
            vec![old_root.clone()],
            ScanOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(first.added_count, 2);
    let ids_before: Vec<i64> = library
        .list_songs()
        .await
        .unwrap()
        .into_iter()
        .map(|s| s.id)
        .collect();

    // 整体搬迁根目录到新挂载点并调用 update_library_root 重绑
    let new_root = dir.path().join("nas_music");
    std::fs::rename(&old_root, &new_root).unwrap();
    let updated_root = library
        .repository()
        .update_library_root(root.id, Some(new_root.to_str().unwrap()), None, None, None)
        .await
        .unwrap();
    assert_eq!(updated_root.path, new_root.to_string_lossy());
    assert_eq!(updated_root.song_count, 2);

    // 增量重扫新根目录：全部命中跳过，0 新增 0 删，song_id 原封不动
    let rescan = manager
        .run_scan_and_wait(
            library.clone(),
            None,
            vec![new_root.clone()],
            ScanOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(rescan.added_count, 0);
    assert_eq!(rescan.pruned_count, 0);
    assert_eq!(rescan.error_count, 0);
    assert_eq!(rescan.skipped_count, 2);

    let ids_after: Vec<i64> = library
        .list_songs()
        .await
        .unwrap()
        .into_iter()
        .map(|s| s.id)
        .collect();
    assert_eq!(ids_after, ids_before);
}
