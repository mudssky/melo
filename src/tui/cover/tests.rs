use std::path::PathBuf;

use super::{
    CoverCache, CoverLoadResult, CoverProtocol, CoverRenderMode, CoverSlot, cover_fallback_summary,
    cover_status_summary, detect_cover_protocol_from_env, load_cover_from_path,
    paint_cover_graphics, raster_from_samples, render_ascii_half_blocks, render_cover_lines,
    render_mode_for, render_placeholder_lines, resolvable_cover_path, sample_image_rgb,
};

#[test]
fn detect_cover_protocol_prefers_kitty_then_iterm_then_sixel() {
    let kitty = detect_cover_protocol_from_env(&[("TERM".to_string(), "xterm-kitty".to_string())]);
    assert_eq!(kitty, CoverProtocol::Kitty);

    let kitty_window =
        detect_cover_protocol_from_env(&[("KITTY_WINDOW_ID".to_string(), "1".to_string())]);
    assert_eq!(kitty_window, CoverProtocol::Kitty);

    let iterm =
        detect_cover_protocol_from_env(&[("TERM_PROGRAM".to_string(), "iTerm.app".to_string())]);
    assert_eq!(iterm, CoverProtocol::Iterm2);

    let sixel = detect_cover_protocol_from_env(&[("TERM".to_string(), "xterm-sixel".to_string())]);
    assert_eq!(sixel, CoverProtocol::Sixel);
}

#[test]
fn unsupported_terminal_returns_text_fallback() {
    let protocol = detect_cover_protocol_from_env(&[]);
    assert_eq!(protocol, CoverProtocol::Unsupported);
    assert_eq!(
        cover_fallback_summary(protocol, Some("/tmp/cover.jpg")),
        "Cover unsupported in this terminal"
    );
    assert_eq!(cover_fallback_summary(protocol, None), "No cover available");
}

#[test]
fn render_mode_maps_graphics_and_ascii() {
    assert_eq!(
        render_mode_for(CoverProtocol::Kitty),
        CoverRenderMode::Graphics(CoverProtocol::Kitty)
    );
    assert_eq!(
        render_mode_for(CoverProtocol::Unsupported),
        CoverRenderMode::AsciiBlocks
    );
}

#[test]
fn sample_and_half_blocks_preserve_dimensions() {
    let mut img = image::RgbaImage::new(4, 4);
    for (x, y, pixel) in img.enumerate_pixels_mut() {
        *pixel = image::Rgba([x as u8 * 40, y as u8 * 40, 128, 255]);
    }
    let dynamic = image::DynamicImage::ImageRgba8(img);
    let samples = sample_image_rgb(&dynamic, 2, 4);
    assert_eq!(samples.len(), 4);
    assert_eq!(samples[0].len(), 2);

    let lines = render_ascii_half_blocks(&samples);
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].spans.len(), 2);
}

#[test]
fn placeholder_lines_include_message() {
    let lines = render_placeholder_lines("no cover", 12, 5);
    assert!(lines.len() >= 3);
    let joined = lines
        .iter()
        .map(|line| {
            line.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(joined.contains("no cover"));
    assert!(joined.contains('┌'));
    assert!(joined.contains('└'));
}

#[test]
fn cover_cache_loads_and_evicts() {
    let mut cache = CoverCache::new(2);
    cache.set_active_song(Some(1));
    cache.mark_loading(1);
    assert!(matches!(cache.get(1), CoverSlot::Loading));

    let raster = raster_from_samples(1, "/tmp/a.jpg", vec![vec![(1, 2, 3), (4, 5, 6)]]);
    cache.apply_load_result(CoverLoadResult {
        song_id: 1,
        source_path: "/tmp/a.jpg".into(),
        result: Ok(raster),
    });
    assert!(matches!(cache.get(1), CoverSlot::Ready(_)));

    cache.mark_missing(2);
    cache.mark_missing(3);
    // active=1 与最新写入保留，容量 2 时会淘汰非焦点条目。
    assert!(cache.slots_len_for_test() <= 2);
    assert!(matches!(cache.get(1), CoverSlot::Ready(_)));
}

#[test]
fn cover_status_summary_reports_loading_and_failure() {
    assert_eq!(
        cover_status_summary(&CoverSlot::Loading, CoverProtocol::Unsupported, None),
        "封面加载中..."
    );
    assert_eq!(
        cover_status_summary(
            &CoverSlot::Failed {
                message: "boom".into()
            },
            CoverProtocol::Kitty,
            None
        ),
        "封面加载失败: boom"
    );
}

#[test]
fn load_cover_from_path_reads_png() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cover.png");
    let mut img = image::RgbaImage::new(8, 8);
    for pixel in img.pixels_mut() {
        *pixel = image::Rgba([200, 10, 30, 255]);
    }
    image::DynamicImage::ImageRgba8(img)
        .save(&path)
        .expect("save png");

    let raster = load_cover_from_path(9, &path, 4, 2).expect("load cover");
    assert_eq!(raster.song_id, 9);
    assert_eq!(raster.samples.len(), 4);
    assert_eq!(raster.samples[0].len(), 4);
    assert!(raster.image.is_some());

    let lines = render_cover_lines(
        &CoverSlot::Ready(std::sync::Arc::new(raster)),
        CoverProtocol::Unsupported,
        4,
        2,
    );
    assert_eq!(lines.len(), 2);
}

#[test]
fn resolvable_cover_path_only_accepts_sidecar() {
    assert_eq!(resolvable_cover_path("embedded", Some("/tmp/x.jpg")), None);
    assert_eq!(
        resolvable_cover_path("sidecar", Some("/tmp/cover.jpg")),
        Some("/tmp/cover.jpg".into())
    );
    assert_eq!(resolvable_cover_path("sidecar", Some("  ")), None);
}

#[test]
fn paint_cover_graphics_skips_unsupported() {
    let img = image::DynamicImage::ImageRgba8(image::RgbaImage::new(2, 2));
    assert!(!paint_cover_graphics(
        CoverProtocol::Unsupported,
        &img,
        0,
        0,
        2,
        2
    ));
}

#[test]
fn path_buf_roundtrip_for_loader_signature() {
    // 仅保证 PathBuf 与 loader 签名兼容，避免后续重构踩坑。
    let path = PathBuf::from("/tmp/not-exist-cover.jpg");
    let err = load_cover_from_path(1, &path, 2, 2).unwrap_err();
    assert!(err.contains("open_failed"));
}

impl CoverCache {
    /// 测试辅助：当前槽位数量。
    fn slots_len_for_test(&self) -> usize {
        self.slots.len()
    }
}
