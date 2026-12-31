use serde_json::json;

use super::{
    Align, display_width, format_bytes, format_count, format_dimensions, format_duration_secs,
    format_elapsed_ms, format_percent, render_cover_compress, render_cover_stats,
    render_generic_human, render_table,
};
use crate::domain::library::cover_compress::{
    CompressCoverItemResult, CompressCoversResult, CoverFormatBucket, CoverLibraryStatsResponse,
    CoverSizeBuckets, OversizedCoverItem,
};

#[test]
fn format_bytes_scales_across_units() {
    assert_eq!(format_bytes(0), "0 B");
    assert_eq!(format_bytes(512), "512 B");
    assert_eq!(format_bytes(1024), "1.0 KB");
    assert_eq!(format_bytes(660_890), "645.4 KB");
    assert_eq!(format_bytes(5_693_767), "5.43 MB");
    assert_eq!(format_bytes(203_843_174), "194.4 MB");
    assert_eq!(format_bytes(2 * 1024 * 1024 * 1024), "2.00 GB");
}

#[test]
fn format_helpers_handle_counts_durations_elapsed_and_percents() {
    assert_eq!(format_count(42), "42");
    assert_eq!(format_count(3370), "3,370");
    assert_eq!(format_count(25_148_305), "25,148,305");
    assert_eq!(format_duration_secs(246.0), "04:06");
    assert_eq!(format_duration_secs(3725.0), "1:02:05");
    assert_eq!(format_elapsed_ms(420), "420 ms");
    assert_eq!(format_elapsed_ms(1450), "1.4 s");
    assert_eq!(format_elapsed_ms(135_000), "2m 15s");
    assert_eq!(format_percent(3334, 3370), "98.9%");
    assert_eq!(format_percent(0, 0), "0.0%");
    assert_eq!(format_dimensions(Some(1600), Some(1600)), "1600×1600");
    assert_eq!(format_dimensions(None, None), "-");
}

#[test]
fn cjk_display_width_and_table_alignment_work() {
    assert_eq!(display_width("abc"), 3);
    assert_eq!(display_width("中文"), 4);
    let table = render_table(
        &[("来源", Align::Left), ("大小", Align::Right)],
        &[
            vec!["embedded".to_string(), "522.8 MB".to_string()],
            vec!["外置".to_string(), "6.8 MB".to_string()],
        ],
        "  ",
    );
    assert!(table.contains("embedded  522.8 MB"));
    assert!(table.contains("外置        6.8 MB"));
}

#[test]
fn render_generic_human_formats_semantic_byte_and_time_fields() {
    let payload = json!({
        "ok": true,
        "index_bytes": 150_890_000u64,
        "elapsed_ms": 420u64,
        "duration_seconds": 185.0,
        "items": ["a", "b"]
    });
    let text = render_generic_human(&payload);
    assert!(text.contains("ok: 是"));
    assert!(text.contains("index_bytes: 143.9 MB"));
    assert!(text.contains("elapsed_ms: 420 ms"));
    assert!(text.contains("duration_seconds: 03:05"));
    assert!(text.contains("items: a, b"));
}

#[test]
fn render_cover_stats_and_compress_produce_human_readable_summaries() {
    let stats = CoverLibraryStatsResponse {
        total_songs: 3370,
        songs_with_artwork: 3179,
        songs_without_artwork: 191,
        backfilled_count: 12,
        min_bytes: 1024 * 1024,
        oversized_count: 130,
        oversized_total_bytes: 203_843_174,
        by_format: vec![CoverFormatBucket {
            source_kind: "embedded".to_string(),
            mime: "image/png".to_string(),
            count: 468,
            total_bytes: 309_329_920,
            avg_bytes: 660_961,
        }],
        size_buckets: CoverSizeBuckets {
            under_200kb: 2131,
            kb_200_to_500: 495,
            kb_500_to_1mb: 423,
            mb_1_to_2: 118,
            over_2mb: 12,
        },
        top_oversized: vec![OversizedCoverItem {
            song_id: 3235,
            title: "金牛座".to_string(),
            audio_format: Some("mp3".to_string()),
            source_kind: "embedded".to_string(),
            mime: Some("image/jpeg".to_string()),
            byte_size: 5_693_767,
            width: Some(3000),
            height: Some(3000),
            path: "/music/a.mp3".to_string(),
        }],
    };
    let stats_text = render_cover_stats(&stats);
    assert!(stats_text.contains("3,370 首"));
    assert!(stats_text.contains("194.4 MB"));
    assert!(stats_text.contains("5.43 MB"));
    assert!(stats_text.contains("3000×3000"));

    let compress = CompressCoversResult {
        dry_run: true,
        scanned_songs: 3149,
        candidate_songs: 1,
        compressed_songs: 1,
        skipped_read_only: 0,
        skipped_not_smaller: 0,
        skipped_unsupported: 0,
        error_count: 0,
        original_total_bytes: 5_693_767,
        compressed_total_bytes: 256_000,
        saved_bytes: 5_437_767,
        items: vec![CompressCoverItemResult {
            song_id: 3235,
            title: "金牛座".to_string(),
            audio_format: Some("mp3".to_string()),
            status: "would_compress".to_string(),
            original_mime: Some("image/png".to_string()),
            new_mime: Some("image/jpeg".to_string()),
            original_bytes: 5_693_767,
            new_bytes: 256_000,
            original_width: Some(3000),
            original_height: Some(3000),
            new_width: Some(1200),
            new_height: Some(1200),
            message: None,
        }],
    };
    let compress_text = render_cover_compress(&compress);
    assert!(compress_text.contains("dry-run"));
    assert!(compress_text.contains("5.43 MB -> 250.0 KB"));
    assert!(compress_text.contains("PNG->JPEG"));
    assert!(compress_text.contains("--apply"));
}
