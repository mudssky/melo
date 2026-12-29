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
