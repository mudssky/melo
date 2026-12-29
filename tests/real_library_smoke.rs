use std::path::Path;

use melo::core::config::settings::Settings;
use melo::core::db::bootstrap::DatabaseBootstrap;
use melo::domain::library::metadata::{EmbeddedArtwork, LyricsSourceKind};
use melo::domain::library::repository::LibraryRepository;
use melo::domain::library::service::LibraryService;
use melo::domain::library::tag_writer::{EmbeddedTagPatch, write_embedded_tags_atomic};
use tempfile::tempdir;

/// 使用本机真实曲库 `/mnt/data/MusicLibrary` 做只读扫描与临时副本原子写回验证。
///
/// 在 CI 或无该目录的环境中自动跳过；绝不修改 `/mnt/data/MusicLibrary` 内任何原文件。
#[tokio::test]
#[ignore = "真实曲库仅允许显式手动验收"]
async fn real_music_library_readonly_scan_and_temp_copy_tag_writeback() {
    let real_root = Path::new("/mnt/data/MusicLibrary");
    if !real_root.is_dir() {
        return;
    }

    let temp = tempdir().unwrap();
    let mut settings = Settings::for_test(temp.path().join("real-smoke.db"));
    settings.library.read_only = true;
    DatabaseBootstrap::new(&settings).init().await.unwrap();

    // 1. 只读扫描一个真实专辑目录并验证 SQLite + FTS5 检索
    let album_dir = real_root.join("Album/Blocking the Sky");
    if album_dir.is_dir() {
        let service = LibraryService::with_lofty(settings.clone());
        service.scan_paths(&[album_dir]).await.unwrap();

        let repo = LibraryRepository::new(settings.clone());
        let songs = repo.list_songs().await.unwrap();
        assert!(!songs.is_empty(), "真实专辑目录应至少扫出 1 首曲目");

        let stats = repo.library_stats().await.unwrap();
        assert_eq!(stats.songs as usize, songs.len());

        // 取第一首歌标题的首词验证 FTS5 索引
        if let Some(word) = songs[0].title.split_whitespace().next() {
            let fts = repo.search_fts(word, 10).await.unwrap();
            assert!(!fts.is_empty(), "FTS5 应能检索到真实曲目标题: {word}");
        }
    }

    // 2. 将真实 FLAC 与 M4A 复制到临时目录，测试 lofty 0.26 原子写回内嵌 LRC 歌词与封面
    let sample_candidates = [
        real_root.join("VocaloidCN/中华粘土娘 - 洛天依.flac"),
        real_root.join("VocaloidCN/星之回响 - 纳兰寻风_中V全员翻唱.m4a"),
    ];
    for source in sample_candidates {
        if !source.is_file() {
            continue;
        }
        let copy_path = temp.path().join(source.file_name().unwrap());
        std::fs::copy(&source, &copy_path).unwrap();

        let lrc = "[00:00.50]Melo v2 原子内嵌歌词测试\n[00:03.20]音频文件即单一真源";
        let patch = EmbeddedTagPatch {
            lyrics: Some(lrc.to_string()),
            cover: Some(EmbeddedArtwork {
                mime: Some("image/png".to_string()),
                bytes: vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00],
            }),
            ..Default::default()
        };

        // 只读开关打开时必须拦截
        let err = write_embedded_tags_atomic(&copy_path, &patch, true).unwrap_err();
        assert!(err.to_string().contains("library_read_only"));

        // 只读关闭时原子写回并回读校验通过
        let verified = write_embedded_tags_atomic(&copy_path, &patch, false).unwrap();
        assert_eq!(verified.lyrics.as_deref(), Some(lrc));
        assert_eq!(verified.lyrics_source_kind, LyricsSourceKind::Embedded);
        assert_eq!(verified.lyrics_format.as_deref(), Some("lrc"));
        assert!(verified.embedded_artwork.is_some());
    }
}
