use std::io::Cursor;
use std::path::PathBuf;

use camino::Utf8PathBuf;
use image::{ImageFormat, Rgba, RgbaImage};

use super::{
    CompressCoversInput, CompressedCoverOutcome, CoverCompressFormat, CoverLibraryStatsOptions,
    compress_cover_image, compress_library_covers, get_cover_library_stats, parse_byte_size_spec,
};
use crate::core::config::settings::Settings;
use crate::core::db::bootstrap::DatabaseBootstrap;
use crate::core::db::connection::connect;
use crate::domain::library::lofty_reader::LoftyMetadataReader;
use crate::domain::library::metadata::{EmbeddedArtwork, MetadataReader};
use crate::domain::library::service::LibraryService;
use crate::domain::library::tag_writer::{EmbeddedTagPatch, write_embedded_tags_atomic};

fn build_gradient_png(width: u32, height: u32, transparent_corner: bool) -> Vec<u8> {
    let mut img = RgbaImage::new(width, height);
    for (x, y, px) in img.enumerate_pixels_mut() {
        let r = ((x * 255) / width.max(1)) as u8;
        let g = ((y * 255) / height.max(1)) as u8;
        let b = (((x ^ y) * 13) % 255) as u8;
        let a = if transparent_corner && x < 16 && y < 16 {
            128
        } else {
            255
        };
        *px = Rgba([r, g, b, a]);
    }
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, ImageFormat::Png).unwrap();
    out.into_inner()
}

fn fixture_mp3() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/full_test.mp3")
}

async fn setup_library(temp: &tempfile::TempDir, read_only: bool) -> (Settings, LibraryService) {
    let db_path = temp.path().join("melo.db");
    let mut settings = Settings::default();
    settings.database.path = Utf8PathBuf::from_path_buf(db_path).unwrap();
    settings.library.read_only = read_only;
    DatabaseBootstrap::new(&settings).init().await.unwrap();
    let library = LibraryService::with_lofty(settings.clone());
    (settings, library)
}

#[test]
fn parse_byte_size_spec_handles_human_units() {
    assert_eq!(parse_byte_size_spec("1M").unwrap(), 1024 * 1024);
    assert_eq!(parse_byte_size_spec("2MB").unwrap(), 2 * 1024 * 1024);
    assert_eq!(parse_byte_size_spec("500k").unwrap(), 500 * 1024);
    assert_eq!(parse_byte_size_spec("1048576").unwrap(), 1_048_576);
    assert_eq!(parse_byte_size_spec("1.5M").unwrap(), 1_572_864);
    assert!(parse_byte_size_spec("").is_err());
    assert!(parse_byte_size_spec("-1M").is_err());
}

#[test]
fn compress_cover_image_converts_opaque_png_to_jpeg_and_resizes() {
    let png = build_gradient_png(1600, 1600, false);
    let outcome = compress_cover_image(&png, 1200, 88, CoverCompressFormat::Auto).unwrap();
    match outcome {
        CompressedCoverOutcome::Compressed {
            bytes,
            mime,
            original_width,
            original_height,
            new_width,
            new_height,
        } => {
            assert_eq!(mime, "image/jpeg");
            assert_eq!((original_width, original_height), (1600, 1600));
            assert_eq!((new_width, new_height), (1200, 1200));
            assert!(bytes.len() < png.len());
        }
        other => panic!("expected Compressed, got {other:?}"),
    }
}

#[test]
fn compress_cover_image_preserves_true_transparency_in_auto_mode() {
    let png = build_gradient_png(1600, 1600, true);
    let outcome = compress_cover_image(&png, 800, 88, CoverCompressFormat::Auto).unwrap();
    match outcome {
        CompressedCoverOutcome::Compressed {
            bytes,
            mime,
            new_width,
            new_height,
            ..
        } => {
            assert_eq!(mime, "image/png");
            assert_eq!((new_width, new_height), (800, 800));
            assert!(bytes.len() < png.len());
        }
        other => panic!("expected transparent PNG preserved in Auto mode, got {other:?}"),
    }

    let forced_jpeg = compress_cover_image(&png, 800, 88, CoverCompressFormat::Jpeg).unwrap();
    match forced_jpeg {
        CompressedCoverOutcome::Compressed { mime, .. } => assert_eq!(mime, "image/jpeg"),
        other => panic!("expected forced JPEG, got {other:?}"),
    }
}

#[tokio::test]
async fn cover_stats_backfill_and_compress_end_to_end_updates_audio_and_db() {
    let temp = tempfile::tempdir().unwrap();
    let music_dir = temp.path().join("music");
    std::fs::create_dir_all(&music_dir).unwrap();
    let mp3_path = music_dir.join("large_cover.mp3");
    std::fs::copy(fixture_mp3(), &mp3_path).unwrap();

    // 写入一张大分辨率 PNG 内嵌封面
    let big_png = build_gradient_png(1600, 1600, false);
    let orig_cover_len = big_png.len() as u64;
    write_embedded_tags_atomic(
        &mp3_path,
        &EmbeddedTagPatch {
            title: Some("Oversized Cover Track".to_string()),
            cover: Some(EmbeddedArtwork {
                bytes: big_png,
                mime: Some("image/png".to_string()),
            }),
            ..Default::default()
        },
        false,
    )
    .unwrap();

    let (settings, library) = setup_library(&temp, false).await;
    let song_id = library.ensure_song_id_for_path(&mp3_path).await.unwrap();

    // 1. 模拟存量老库（artwork_refs.byte_size/width/height 为 NULL），验证 stats 能自动回填
    let pool = connect(&settings).await.unwrap();
    sqlx::query("UPDATE artwork_refs SET byte_size = NULL, width = NULL, height = NULL")
        .execute(&pool)
        .await
        .unwrap();

    let stats = get_cover_library_stats(
        &library,
        &CoverLibraryStatsOptions {
            min_bytes: 50 * 1024,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(stats.total_songs, 1);
    assert_eq!(stats.songs_with_artwork, 1);
    assert_eq!(stats.backfilled_count, 1);
    assert_eq!(stats.oversized_count, 1);
    assert_eq!(stats.top_oversized[0].byte_size, orig_cover_len);
    assert_eq!(stats.top_oversized[0].width, Some(1600));
    assert_eq!(stats.top_oversized[0].height, Some(1600));

    // 2. 先 dry_run 预览，确认不会改动音频文件
    let preview = compress_library_covers(
        &library,
        &CompressCoversInput {
            min_bytes: 50 * 1024,
            max_dim: 1000,
            quality: 85,
            format: CoverCompressFormat::Auto,
            dry_run: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(preview.dry_run);
    assert_eq!(preview.compressed_songs, 1);
    assert!(preview.saved_bytes > 0);
    assert_eq!(preview.items[0].status, "would_compress");
    let still_orig = LoftyMetadataReader
        .read(&mp3_path)
        .unwrap()
        .embedded_artwork
        .unwrap();
    assert_eq!(still_orig.bytes.len() as u64, orig_cover_len);

    // 3. 只读保护校验：开启 read_only 后即使 dry_run=false 也绝不修改原文件
    let mut ro_settings = settings.clone();
    ro_settings.library.read_only = true;
    let ro_library = LibraryService::with_lofty(ro_settings);
    let ro_result = compress_library_covers(
        &ro_library,
        &CompressCoversInput {
            min_bytes: 50 * 1024,
            max_dim: 1000,
            quality: 85,
            format: CoverCompressFormat::Auto,
            dry_run: false,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(ro_result.skipped_read_only, 1);
    assert_eq!(ro_result.compressed_songs, 0);

    // 4. 正式执行压缩写回，验证文件变小、音频可读且数据库元数据同步刷新
    let applied = compress_library_covers(
        &library,
        &CompressCoversInput {
            min_bytes: 50 * 1024,
            max_dim: 1000,
            quality: 85,
            format: CoverCompressFormat::Auto,
            dry_run: false,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(!applied.dry_run);
    assert_eq!(applied.compressed_songs, 1);
    assert_eq!(applied.error_count, 0);
    assert_eq!(applied.items[0].song_id, song_id);
    assert_eq!(applied.items[0].status, "compressed");
    assert_eq!(applied.items[0].new_mime.as_deref(), Some("image/jpeg"));
    assert!(applied.items[0].new_bytes < orig_cover_len);

    let after_meta = LoftyMetadataReader.read(&mp3_path).unwrap();
    assert_eq!(after_meta.title, "Oversized Cover Track");
    let after_art = after_meta.embedded_artwork.unwrap();
    assert_eq!(after_art.bytes.len() as u64, applied.items[0].new_bytes);

    let after_ref = library.artwork_for_song(song_id).await.unwrap().unwrap();
    assert_eq!(after_ref.mime.as_deref(), Some("image/jpeg"));
    assert_eq!(after_ref.byte_size, Some(applied.items[0].new_bytes as i64));
    assert_eq!(after_ref.width, Some(1000));
    assert_eq!(after_ref.height, Some(1000));
}
