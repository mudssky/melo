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
