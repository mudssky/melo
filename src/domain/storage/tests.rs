use std::path::PathBuf;

use base64::Engine as _;
use camino::Utf8PathBuf;
use tempfile::tempdir;

use super::*;
use crate::core::config::settings::Settings;
use crate::core::db::bootstrap::DatabaseBootstrap;
use crate::domain::library::lofty_reader::LoftyMetadataReader;
use crate::domain::library::metadata::MetadataReader;
use crate::domain::library::sidecar::{AssetSaveTarget, SaveSongAssetsInput, save_song_assets};

fn fixture_mp3() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/full_test.mp3")
}

fn tiny_png_bytes() -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(2, 2, image::Rgba([220, 88, 120, 255]));
    let mut buf = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut buf, image::ImageFormat::Png)
        .expect("encode png");
    buf.into_inner()
}

async fn setup_env(
    temp: &tempfile::TempDir,
    read_only: bool,
) -> (Settings, LibraryService, BlobStore) {
    let db_path = temp.path().join("melo.db");
    let mut settings = Settings::default();
    settings.database.path = Utf8PathBuf::from_path_buf(db_path).unwrap();
    settings.library.read_only = read_only;
    DatabaseBootstrap::new(&settings).init().await.unwrap();
    let library = LibraryService::with_lofty(settings.clone());
    let blobs = BlobStore::from_settings(&settings);
    (settings, library, blobs)
}

#[tokio::test]
async fn blob_store_deduplicates_content_and_gcs_unreferenced_orphans() {
    let temp = tempdir().unwrap();
    let (_settings, _library, store) = setup_env(&temp, false).await;

    let payload = tiny_png_bytes();
    let first = store
        .put_blob(BlobKind::PlaylistCover, "image/png", &payload)
        .await
        .unwrap();
    let second = store
        .put_blob(BlobKind::PlaylistCover, "image/png", &payload)
        .await
        .unwrap();
    assert_eq!(first.sha256, second.sha256);
    assert_eq!(
        first.storage_key,
        BlobStore::storage_key_for_sha256(&first.sha256)
    );
    assert!(store.root().join(&first.storage_key).is_file());

    let (read_rec, read_bytes) = store.read_blob(&first.sha256).await.unwrap().unwrap();
    assert_eq!(read_rec.mime, "image/png");
    assert_eq!(read_bytes, payload);

    // 尚未被任何歌单或覆盖层引用，统计应识别为 1 个孤儿并可被安全 GC
    let overview = store
        .storage_overview(&temp.path().join("transcode"), 1024 * 1024)
        .await
        .unwrap();
    assert_eq!(overview.total_blobs, 1);
    assert_eq!(overview.orphan_blobs, 1);
    assert_eq!(overview.orphan_blob_bytes, payload.len() as u64);

    let gc = store.gc_orphan_blobs().await.unwrap();
    assert_eq!(gc.deleted_blobs, 1);
    assert_eq!(gc.freed_bytes, payload.len() as u64);
    assert_eq!(gc.remaining_blobs, 0);
    assert!(!store.root().join(&first.storage_key).exists());
}

#[tokio::test]
async fn readonly_overlay_stored_in_blob_store_can_writeback_after_unlock() {
    let temp = tempdir().unwrap();
    let music_dir = temp.path().join("music");
    std::fs::create_dir_all(&music_dir).unwrap();
    let song_path = music_dir.join("晴天.mp3");
    std::fs::copy(fixture_mp3(), &song_path).unwrap();

    // 1. 只读模式下保存覆盖层封面与歌词 -> 自动存入 OpenDAL BlobStore
    let (mut settings, ro_library, store) = setup_env(&temp, true).await;
    let song_id = ro_library
        .ensure_song_id_for_path(&song_path)
        .await
        .unwrap();
    let png = tiny_png_bytes();
    let png_b64 = format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&png)
    );
    let saved = save_song_assets(
        &ro_library,
        song_id,
        SaveSongAssetsInput {
            target: AssetSaveTarget::Sidecar,
            allow_overlay_fallback: true,
            lyrics: Some("[00:01.00]故事的小黄花".to_string()),
            cover_base64: Some(png_b64),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(saved.storage_mode, "overlay");
    assert!(saved.lyrics_path.as_deref().unwrap().starts_with("blob://"));
    assert!(saved.cover_path.as_deref().unwrap().starts_with("blob://"));

    // 验证覆盖层受引用保护，GC 绝不误删
    let gc_protected = store.gc_orphan_blobs().await.unwrap();
    assert_eq!(gc_protected.deleted_blobs, 0);
    assert_eq!(gc_protected.remaining_blobs, 2);

    let list_ro = store.list_active_overlays(&ro_library).await.unwrap();
    assert_eq!(list_ro.total_songs, 1);
    assert_eq!(list_ro.read_only_count, 1);
    assert!(list_ro.items[0].has_lyrics_overlay);
    assert!(list_ro.items[0].has_artwork_overlay);

    // 只读状态下批量回写必须安全跳过
    let wb_ro = store
        .writeback_overlays_into_audio(&ro_library, OverlayWritebackInput::default())
        .await
        .unwrap();
    assert_eq!(wb_ro.written_songs, 0);
    assert_eq!(wb_ro.skipped_read_only, 1);

    // 2. 解除只读保护后一键批量回写进音频本体并自动回收孤儿 Blob
    settings.library.read_only = false;
    let rw_library = LibraryService::with_lofty(settings.clone());
    let wb = store
        .writeback_overlays_into_audio(
            &rw_library,
            OverlayWritebackInput {
                song_ids: None,
                gc_orphans: true,
                dry_run: false,
            },
        )
        .await
        .unwrap();
    assert_eq!(wb.written_songs, 1);
    assert_eq!(wb.gc_deleted_blobs, 2);
    assert!(wb.gc_freed_bytes > 0);

    // 验证音频本体已写入内嵌歌词与封面，覆盖层已清空
    let embedded = LoftyMetadataReader.read(&song_path).unwrap();
    assert_eq!(embedded.lyrics.as_deref(), Some("[00:01.00]故事的小黄花"));
    assert!(embedded.embedded_artwork.is_some());
    assert_eq!(
        store
            .list_active_overlays(&rw_library)
            .await
            .unwrap()
            .total_songs,
        0
    );
}

#[tokio::test]
async fn metadata_overlay_survives_rescan_supports_dry_run_and_atomic_writeback() {
    let temp = tempdir().unwrap();
    let music_dir = temp.path().join("music");
    std::fs::create_dir_all(&music_dir).unwrap();
    let song_path = music_dir.join("夜曲.mp3");
    std::fs::copy(fixture_mp3(), &song_path).unwrap();
    let original_bytes = std::fs::read(&song_path).unwrap();

    // 1. 只读曲库下即使请求 embedded 也会自动安全回落到本地覆盖层，零修改原文件且绝不改路径
    let (mut settings, ro_library, store) = setup_env(&temp, true).await;
    let song_id = ro_library
        .ensure_song_id_for_path(&song_path)
        .await
        .unwrap();

    let patch = EmbeddedTagPatch {
        title: Some("夜曲（覆盖层新版）".to_string()),
        artist: Some("周杰伦".to_string()),
        album: Some("十一月的萧邦".to_string()),
        genre: Some("Pop".to_string()),
        ..Default::default()
    };
    let updated = ro_library
        .update_song_tags_with_policy(
            song_id,
            &patch,
            Some(crate::core::config::settings::MetadataSaveStrategy::Embedded),
            true,
        )
        .await
        .unwrap();
    assert_eq!(updated.storage_mode, "overlay");
    assert!(updated.used_overlay_fallback);
    assert_eq!(updated.title, "夜曲（覆盖层新版）");
    assert_eq!(updated.artist.as_deref(), Some("周杰伦"));
    assert_eq!(updated.album.as_deref(), Some("十一月的萧邦"));
    assert_eq!(updated.genre.as_deref(), Some("Pop"));
    assert!(song_path.is_file());
    assert_eq!(std::fs::read(&song_path).unwrap(), original_bytes);

    // 2. 重扫曲库后基础元数据覆盖层必须自动保留不丢失
    ro_library
        .ensure_song_id_for_path(&song_path)
        .await
        .unwrap();
    let after_rescan = ro_library
        .repository()
        .track_content(song_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(after_rescan.title, "夜曲（覆盖层新版）");
    assert_eq!(after_rescan.artist.as_deref(), Some("周杰伦"));
    assert_eq!(after_rescan.album.as_deref(), Some("十一月的萧邦"));
    assert_eq!(after_rescan.genre.as_deref(), Some("Pop"));
    assert!(after_rescan.has_metadata_overlay);

    // 3. 覆盖层清单准确展示基础元数据覆盖明细
    let overlays = store.list_active_overlays(&ro_library).await.unwrap();
    assert_eq!(overlays.total_songs, 1);
    assert_eq!(overlays.read_only_count, 1);
    assert!(overlays.items[0].has_metadata_overlay);
    assert_eq!(
        overlays.items[0]
            .metadata_overlay
            .as_ref()
            .and_then(|m| m.title.as_deref()),
        Some("夜曲（覆盖层新版）")
    );

    // 4. 解除只读后先 dry_run 预览（不改文件与数据库），再正式原子写回音频本体
    settings.library.read_only = false;
    let rw_library = LibraryService::with_lofty(settings.clone());

    let preview = store
        .writeback_overlays_into_audio(
            &rw_library,
            OverlayWritebackInput {
                song_ids: Some(vec![song_id]),
                gc_orphans: true,
                dry_run: true,
            },
        )
        .await
        .unwrap();
    assert!(preview.dry_run);
    assert_eq!(preview.written_songs, 1);
    assert_eq!(preview.items[0].status, "would_write_back");
    assert!(preview.items[0].wrote_metadata);
    assert_eq!(std::fs::read(&song_path).unwrap(), original_bytes);

    let wb = store
        .writeback_overlays_into_audio(
            &rw_library,
            OverlayWritebackInput {
                song_ids: Some(vec![song_id]),
                gc_orphans: true,
                dry_run: false,
            },
        )
        .await
        .unwrap();
    assert!(!wb.dry_run);
    assert_eq!(wb.written_songs, 1);
    assert!(wb.items[0].wrote_metadata);

    // 验证音频本体已真实写入并释放覆盖层
    let embedded = LoftyMetadataReader.read(&song_path).unwrap();
    assert_eq!(embedded.title, "夜曲（覆盖层新版）");
    assert_eq!(embedded.artist.as_deref(), Some("周杰伦"));
    assert_eq!(embedded.album.as_deref(), Some("十一月的萧邦"));
    assert_eq!(embedded.genre.as_deref(), Some("Pop"));
    assert_eq!(
        store
            .list_active_overlays(&rw_library)
            .await
            .unwrap()
            .total_songs,
        0
    );
}
