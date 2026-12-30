use super::*;
use crate::core::config::settings::AssetSourcePriority;
use crate::domain::library::metadata::{LyricsSourceKind, SongMetadata};

fn sample_metadata(embedded_lyrics: Option<&str>) -> SongMetadata {
    SongMetadata {
        title: "晴天".to_string(),
        artist: Some("周杰伦".to_string()),
        album: Some("叶惠美".to_string()),
        album_artist: None,
        year: Some(2003),
        track_no: Some(3),
        disc_no: Some(1),
        duration_seconds: Some(269.0),
        genre: None,
        lyrics: embedded_lyrics.map(str::to_string),
        lyrics_source_kind: if embedded_lyrics.is_some() {
            LyricsSourceKind::Embedded
        } else {
            LyricsSourceKind::None
        },
        lyrics_format: embedded_lyrics.map(|_| "lrc".to_string()),
        embedded_artwork: None,
        format: Some("flac".to_string()),
        bitrate: None,
        sample_rate: None,
        bit_depth: None,
        channels: None,
        acoustid_id: None,
        acoustid_fingerprint: None,
        ..Default::default()
    }
}

#[test]
fn limits_and_links_are_checked_on_open() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("a.txt");
    std::fs::write(&file, b"123").unwrap();
    assert!(read_asset(&file, 2).is_err());
    assert_eq!(read_asset(&file, 3).unwrap(), b"123");
    #[cfg(unix)]
    {
        let link = tmp.path().join("b.txt");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        assert!(safe_file(&link).is_err());
        assert!(find_sidecar_lyrics(&tmp.path().join("b.mp3")).is_none());
        let dir = tmp.path().join("sub");
        std::os::unix::fs::symlink(tmp.path(), &dir).unwrap();
        assert!(safe_file(&dir.join("a.txt")).is_err());
    }
}

#[test]
fn word_synced_lyrics_and_case_insensitive_sidecars_are_prioritized() {
    let tmp = tempfile::tempdir().unwrap();
    let audio = tmp.path().join("SunnyDay.flac");
    std::fs::write(&audio, b"fake").unwrap();

    // 先写入大写扩展名 .LRC 与带 BOM 的 .TXT，确认大小写不敏感匹配与 BOM 剥离
    std::fs::write(
        tmp.path().join("sunnyday.LRC"),
        "\u{feff}[00:01.00]故事的小黄花\n",
    )
    .unwrap();
    let (_, lrc_text, lrc_fmt) = find_sidecar_lyrics(&audio).expect("should find .LRC");
    assert_eq!(lrc_fmt, "lrc");
    assert_eq!(lrc_text, "[00:01.00]故事的小黄花");

    // 放入逐字 .QRC，优先级应高于 .LRC
    std::fs::write(
        tmp.path().join("SunnyDay.QRC"),
        "[1000,2000]故(1000,500)事(1500,500)",
    )
    .unwrap();
    let (_, _, qrc_fmt) = find_sidecar_lyrics(&audio).expect("should prefer .QRC");
    assert_eq!(qrc_fmt, "qrc");

    // 放入 .ttml，优先级应高于 .QRC/.LRC
    std::fs::write(
        tmp.path().join("SunnyDay.TTML"),
        "<tt><body><div><p begin=\"00:01.000\">故事的小黄花</p></div></body></tt>",
    )
    .unwrap();
    let (_, ttml_text, ttml_fmt) = find_sidecar_lyrics(&audio).expect("should prefer .TTML");
    assert_eq!(ttml_fmt, "ttml");
    assert!(ttml_text.contains("<p begin="));

    // 核对优先级策略切换：默认 Sidecar 优先，EmbeddedFirst 时内嵌优先
    let meta = sample_metadata(Some("[00:02.00]内嵌版本"));
    let sidecar_first =
        resolve_lyrics_with_priority(&audio, &meta, AssetSourcePriority::SidecarFirst).unwrap();
    assert_eq!(sidecar_first.source_kind, LyricsSourceKind::Sidecar);
    assert_eq!(sidecar_first.format, "ttml");

    let embedded_first =
        resolve_lyrics_with_priority(&audio, &meta, AssetSourcePriority::EmbeddedFirst).unwrap();
    assert_eq!(embedded_first.source_kind, LyricsSourceKind::Embedded);
    assert_eq!(embedded_first.text, "[00:02.00]内嵌版本");
}

#[test]
fn cover_lookup_prefers_track_stem_over_directory_case_insensitively() {
    let tmp = tempfile::tempdir().unwrap();
    let audio = tmp.path().join("01. SunnyDay.flac");
    std::fs::write(&audio, b"fake").unwrap();

    // 仅有目录级大写 Cover.PNG 时命中目录级封面
    let dir_cover = tmp.path().join("Cover.PNG");
    std::fs::write(&dir_cover, b"png-dir").unwrap();
    let matched_dir = find_cover_match(&audio).expect("should match dir cover");
    assert_eq!(matched_dir.scope, SidecarCoverScope::Directory);
    assert_eq!(matched_dir.path, dir_cover);

    // 存在与单曲同名的 <track>.JPG 时应优先于目录级 Cover.PNG
    let track_cover = tmp.path().join("01. sunnyday.JPG");
    std::fs::write(&track_cover, b"jpg-track").unwrap();
    let matched_track = find_cover_match(&audio).expect("should prefer track cover");
    assert_eq!(matched_track.scope, SidecarCoverScope::Track);
    assert_eq!(matched_track.path, track_cover);
}

#[test]
fn write_file_atomic_writes_content_and_rejects_traversal() {
    let tmp = tempfile::tempdir().unwrap();
    let target = tmp.path().join("track.lrc");
    write_file_atomic(&target, b"[00:01.00]hello").unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), b"[00:01.00]hello");

    let unsafe_target = tmp.path().join("..").join("escape.lrc");
    assert!(write_file_atomic(&unsafe_target, b"bad").is_err());
}
