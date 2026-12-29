//! TUI 封面艺术：协议探测、缓存、ASCII 色块与失败占位。

use melo::tui::cover::{
    CoverCache, CoverLoadResult, CoverProtocol, CoverRenderMode, CoverSlot, cover_fallback_summary,
    cover_status_summary, detect_cover_protocol_from_env, load_cover_from_path,
    paint_cover_graphics, raster_from_samples, render_ascii_half_blocks, render_cover_lines,
    render_mode_for, render_placeholder_lines, resolvable_cover_path,
};

#[test]
fn tui_cover_protocol_and_fallback_matrix() {
    assert_eq!(
        detect_cover_protocol_from_env(&[("TERM".into(), "xterm-kitty".into())]),
        CoverProtocol::Kitty
    );
    assert_eq!(
        render_mode_for(CoverProtocol::Sixel),
        CoverRenderMode::Graphics(CoverProtocol::Sixel)
    );
    assert_eq!(
        cover_fallback_summary(CoverProtocol::Unsupported, Some("a.jpg")),
        "Cover unsupported in this terminal"
    );
}

#[test]
fn tui_cover_cache_async_result_and_failure_placeholder() {
    let mut cache = CoverCache::new(4);
    cache.set_active_song(Some(42));
    cache.mark_loading(42);
    assert!(matches!(cache.active_slot(), CoverSlot::Loading));
    assert_eq!(
        cover_status_summary(cache.active_slot(), CoverProtocol::Kitty, None),
        "封面加载中..."
    );

    cache.apply_load_result(CoverLoadResult {
        song_id: 42,
        source_path: "/missing.jpg".into(),
        result: Err("open_failed:nope".into()),
    });
    let lines = render_cover_lines(cache.active_slot(), CoverProtocol::Unsupported, 16, 5);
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
    assert!(joined.contains("cover error") || joined.contains("open_failed"));
}

#[test]
fn tui_cover_ascii_blocks_from_png_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("art.png");
    let mut img = image::RgbaImage::new(6, 6);
    for (x, y, pixel) in img.enumerate_pixels_mut() {
        *pixel = image::Rgba([x as u8 * 20, y as u8 * 20, 90, 255]);
    }
    image::DynamicImage::ImageRgba8(img)
        .save(&path)
        .expect("save");

    let raster = load_cover_from_path(7, &path, 3, 2).expect("load");
    assert_eq!(raster.samples.len(), 4);
    let lines = render_ascii_half_blocks(&raster.samples);
    assert_eq!(lines.len(), 2);

    let mut cache = CoverCache::new(2);
    cache.set_active_song(Some(7));
    cache.apply_load_result(CoverLoadResult {
        song_id: 7,
        source_path: path.to_string_lossy().into_owned(),
        result: Ok(raster),
    });
    assert!(matches!(cache.active_slot(), CoverSlot::Ready(_)));
}

#[test]
fn tui_cover_app_status_reflects_slot() {
    let mut app = melo::tui::app::App::new_for_test();
    app.current_track_song_id = Some(3);
    app.cover_protocol = CoverProtocol::Unsupported;
    app.set_cover_focus_song(Some(3));
    app.cover_cache.mark_missing(3);
    app.current_track_cover_summary = Some("无封面".into());
    assert!(app.current_cover_status_summary().contains("无封面"));

    let raster = raster_from_samples(3, "/tmp/c.jpg", vec![vec![(255, 0, 0); 4]; 4]);
    app.apply_cover_load_result(CoverLoadResult {
        song_id: 3,
        source_path: "/tmp/c.jpg".into(),
        result: Ok(raster),
    });
    assert!(app.current_cover_status_summary().contains("ascii"));
}

#[test]
fn tui_cover_detail_lines_keep_failure_visible() {
    let mut app = melo::tui::app::App::new_for_test();
    app.current_track_lyrics = Some("[00:00.00]hello".into());
    app.current_track_song_id = Some(1);
    app.set_cover_focus_song(Some(1));
    app.cover_cache.apply_load_result(CoverLoadResult {
        song_id: 1,
        source_path: "x".into(),
        result: Err("decode_failed".into()),
    });
    let lines = melo::tui::ui::details::render_detail_lines(&app);
    assert!(lines.iter().any(|line| line.contains("hello")));
    assert!(lines.iter().any(|line| line.contains("封面加载失败")));
}

#[test]
fn tui_cover_placeholder_and_sidecar_path_rules() {
    let lines = render_placeholder_lines("no cover", 10, 4);
    assert!(lines.len() >= 3);
    assert_eq!(resolvable_cover_path("embedded", Some("/a.jpg")), None);
    assert_eq!(
        resolvable_cover_path("sidecar", Some("/a.jpg")),
        Some("/a.jpg".into())
    );
    let img = image::DynamicImage::ImageRgba8(image::RgbaImage::new(1, 1));
    assert!(!paint_cover_graphics(
        CoverProtocol::Unsupported,
        &img,
        0,
        0,
        1,
        1
    ));
}
