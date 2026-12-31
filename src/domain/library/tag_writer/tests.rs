use std::path::PathBuf;

use tempfile::tempdir;

use crate::domain::library::lofty_reader::LoftyMetadataReader;
use crate::domain::library::metadata::{EmbeddedArtwork, LyricsSourceKind, MetadataReader};
use crate::domain::library::tag_writer::{EmbeddedTagPatch, write_embedded_tags_atomic};

fn fixture_mp3() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/full_test.mp3")
}

#[test]
fn write_embedded_tags_atomic_embeds_metadata_lrc_and_cover() {
    let temp = tempdir().unwrap();
    let target = temp.path().join("sample.mp3");
    std::fs::copy(fixture_mp3(), &target).unwrap();

    let lrc = "[00:01.00]夜航星\n[00:05.25]向着黑暗深处远航";
    let patch = EmbeddedTagPatch {
        title: Some("夜航星".to_string()),
        artist: Some("不才 / 三体宇宙".to_string()),
        album: Some("我的三体之章北海传".to_string()),
        genre: Some("Soundtrack".to_string()),
        track_no: Some(1),
        disc_no: Some(1),
        lyrics: Some(lrc.to_string()),
        cover: Some(EmbeddedArtwork {
            mime: Some("image/png".to_string()),
            bytes: vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00],
        }),
        ..Default::default()
    };

    let verified = write_embedded_tags_atomic(&target, &patch, false).unwrap();
    assert_eq!(verified.title, "夜航星");
    assert_eq!(verified.artist.as_deref(), Some("不才 / 三体宇宙"));
    assert_eq!(verified.album.as_deref(), Some("我的三体之章北海传"));
    assert_eq!(verified.genre.as_deref(), Some("Soundtrack"));
    assert_eq!(verified.track_no, Some(1));
    assert_eq!(verified.lyrics.as_deref(), Some(lrc));
    assert_eq!(verified.lyrics_source_kind, LyricsSourceKind::Embedded);
    assert_eq!(verified.lyrics_format.as_deref(), Some("lrc"));
    assert_eq!(
        verified
            .embedded_artwork
            .as_ref()
            .and_then(|art| art.mime.as_deref()),
        Some("image/png")
    );

    // 确认无残余临时文件
    let entries: Vec<_> = std::fs::read_dir(temp.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(entries, vec!["sample.mp3".to_string()]);
}

#[test]
fn write_embedded_tags_atomic_blocks_when_read_only_enabled() {
    let temp = tempdir().unwrap();
    let target = temp.path().join("readonly.mp3");
    std::fs::copy(fixture_mp3(), &target).unwrap();
    let before = std::fs::read(&target).unwrap();

    let patch = EmbeddedTagPatch {
        title: Some("Should Not Write".to_string()),
        ..Default::default()
    };
    let err = write_embedded_tags_atomic(&target, &patch, true).unwrap_err();
    assert!(err.to_string().contains("library_read_only"));

    let after = std::fs::read(&target).unwrap();
    assert_eq!(before, after);
    let _ = LoftyMetadataReader.read(&target).unwrap();
}

#[test]
fn write_embedded_tags_atomic_roundtrips_extended_standard_tags_and_melo_extensions() {
    let temp = tempdir().unwrap();
    let target = temp.path().join("extended.mp3");
    std::fs::copy(fixture_mp3(), &target).unwrap();

    let mut custom_fields = std::collections::BTreeMap::new();
    custom_fields.insert("series".to_string(), "Original".to_string());
    custom_fields.insert("data_source".to_string(), "musicbrainz".to_string());

    let patch = EmbeddedTagPatch {
        title: Some("Sample Track".to_string()),
        artist: Some("Sample Artist".to_string()),
        album_artist: Some("Sample Artist".to_string()),
        year: Some(2019),
        bpm: Some(158),
        language: Some("jp".to_string()),
        grouping: Some("OST/Anime".to_string()),
        comment: Some("Sample Edition".to_string()),
        composer: Some("Sample Composer".to_string()),
        lyricist: Some("Sample Lyricist".to_string()),
        compilation: Some(true),
        isrc: Some("JPXX01900001".to_string()),
        melo_tags: Some(vec![
            "语言/日语".to_string(),
            "OST/Anime".to_string(),
            "情绪/高燃".to_string(),
        ]),
        melo_custom_fields: Some(custom_fields.clone()),
        ..Default::default()
    };

    let verified = write_embedded_tags_atomic(&target, &patch, false).unwrap();
    assert_eq!(verified.year, Some(2019));
    assert_eq!(verified.bpm, Some(158));
    assert_eq!(verified.language.as_deref(), Some("jp"));
    assert_eq!(verified.grouping.as_deref(), Some("OST/Anime"));
    assert_eq!(verified.comment.as_deref(), Some("Sample Edition"));
    assert_eq!(verified.composer.as_deref(), Some("Sample Composer"));
    assert_eq!(verified.lyricist.as_deref(), Some("Sample Lyricist"));
    assert!(verified.compilation);
    assert_eq!(verified.isrc.as_deref(), Some("JPXX01900001"));
    assert_eq!(
        verified.embedded_tags,
        vec![
            "OST/Anime".to_string(),
            "情绪/高燃".to_string(),
            "语言/日语".to_string(),
        ]
    );
    assert_eq!(verified.embedded_custom_fields, custom_fields);
}
