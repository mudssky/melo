// Synced from modules/modules/cli-human/rust; edit upstream and re-sync.
use super::{
    Align, display_width, format_bytes, format_count, format_dimensions, format_duration_secs,
    format_elapsed_ms, format_percent, render_table, truncate_display,
};

#[test]
fn format_bytes_conformance() {
    assert_eq!(format_bytes(0), "0 B");
    assert_eq!(format_bytes(512), "512 B");
    assert_eq!(format_bytes(1024), "1.0 KB");
    assert_eq!(format_bytes(660_890), "645.4 KB");
    assert_eq!(format_bytes(5_693_767), "5.43 MB");
    assert_eq!(format_bytes(203_843_174), "194.4 MB");
    assert_eq!(format_bytes(2 * 1024 * 1024 * 1024), "2.00 GB");
}

#[test]
fn scalar_helpers_conformance() {
    assert_eq!(format_count(0), "0");
    assert_eq!(format_count(42), "42");
    assert_eq!(format_count(3370), "3,370");
    assert_eq!(format_count(25_148_305), "25,148,305");
    assert_eq!(format_duration_secs(-1.0), "-");
    assert_eq!(format_duration_secs(0.0), "00:00");
    assert_eq!(format_duration_secs(246.0), "04:06");
    assert_eq!(format_duration_secs(3725.0), "1:02:05");
    assert_eq!(format_elapsed_ms(420), "420 ms");
    assert_eq!(format_elapsed_ms(1460), "1.5 s");
    assert_eq!(format_elapsed_ms(135_000), "2m 15s");
    assert_eq!(format_percent(0, 0), "0.0%");
    assert_eq!(format_percent(3334, 3370), "98.9%");
    assert_eq!(format_percent(1, 1), "100.0%");
    assert_eq!(format_dimensions(Some(1600), Some(1600)), "1600×1600");
    assert_eq!(format_dimensions(None, Some(800)), "-");
}

#[test]
fn cjk_width_truncate_and_table_conformance() {
    assert_eq!(display_width("abc"), 3);
    assert_eq!(display_width("中文"), 4);
    assert_eq!(display_width("hi中文!"), 7);
    assert_eq!(truncate_display("hello", 5), "hello");
    assert_eq!(truncate_display("hello world", 6), "hello…");
    assert_eq!(truncate_display("中文测试标题", 7), "中文测…");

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
