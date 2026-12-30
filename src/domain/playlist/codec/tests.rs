use super::{
    ExportPathMode, ExportSongRecord, PlaylistFileFormat, export_playlist_content,
    parse_playlist_content,
};

fn sample_songs() -> Vec<ExportSongRecord> {
    vec![
        ExportSongRecord {
            id: 1,
            title: "赤伶".to_string(),
            artist: Some("HITA".to_string()),
            album: Some("国风精选".to_string()),
            duration_seconds: Some(266.0),
            path: "/mnt/data/MusicLibrary/VocaloidCN/赤伶 - HITA.flac".to_string(),
            relative_path: Some("VocaloidCN/赤伶 - HITA.flac".to_string()),
            audio_hash: Some("flac-md5:0123456789abcdef0123456789abcdef".to_string()),
            is_favorite: true,
            rating: 9,
        },
        ExportSongRecord {
            id: 2,
            title: "Hello, \"World\" & Stars".to_string(),
            artist: Some("COP & 洛天依".to_string()),
            album: None,
            duration_seconds: Some(198.5),
            path: "/mnt/data/MusicLibrary/VocaloidCN/Hello.mp3".to_string(),
            relative_path: Some("VocaloidCN/Hello.mp3".to_string()),
            audio_hash: None,
            is_favorite: false,
            rating: 0,
        },
    ]
}

#[test]
fn parses_windows_crlf_m3u8_and_roundtrips_relative_m3u8() {
    let raw = "\u{feff}#EXTM3U\r\n#PLAYLIST:国V精选\r\n#EXTINF:266,HITA - 赤伶\r\nD:\\BaiduSyncdisk\\MusicLibrary\\VocaloidCN\\赤伶 - HITA.flac\r\nD:\\BaiduSyncdisk\\MusicLibrary\\VocaloidCN\\大氿歌 - ilem_洛天依.flac\r\n";
    let parsed = parse_playlist_content(raw, None, Some("VocaloidCN.m3u8")).unwrap();
    assert_eq!(parsed.format, PlaylistFileFormat::M3u8);
    assert_eq!(parsed.name.as_deref(), Some("国V精选"));
    assert_eq!(parsed.entries.len(), 2);
    assert_eq!(parsed.entries[0].artist.as_deref(), Some("HITA"));
    assert_eq!(parsed.entries[0].title.as_deref(), Some("赤伶"));
    assert_eq!(
        parsed.entries[0].raw_path.as_deref(),
        Some(r"D:\BaiduSyncdisk\MusicLibrary\VocaloidCN\赤伶 - HITA.flac")
    );

    let exported = export_playlist_content(
        PlaylistFileFormat::M3u8,
        "国V",
        None,
        "static",
        &sample_songs(),
        ExportPathMode::Relative,
    )
    .unwrap();
    assert!(exported.contains("VocaloidCN/赤伶 - HITA.flac"));
    assert!(!exported.contains("/mnt/data/MusicLibrary"));
    let reparsed = parse_playlist_content(&exported, None, Some("out.m3u8")).unwrap();
    assert_eq!(reparsed.entries.len(), 2);
    assert_eq!(reparsed.entries[0].artist.as_deref(), Some("HITA"));
}

#[test]
fn roundtrips_melo_json_pls_xspf_and_csv() {
    let songs = sample_songs();

    // 1. Melo JSON
    let json = export_playlist_content(
        PlaylistFileFormat::Json,
        "我的备份",
        Some("无损备份"),
        "static",
        &songs,
        ExportPathMode::Relative,
    )
    .unwrap();
    let p_json = parse_playlist_content(&json, None, None).unwrap();
    assert_eq!(p_json.format, PlaylistFileFormat::Json);
    assert_eq!(p_json.name.as_deref(), Some("我的备份"));
    assert_eq!(p_json.entries.len(), 2);
    assert_eq!(
        p_json.entries[0].audio_hash.as_deref(),
        Some("flac-md5:0123456789abcdef0123456789abcdef")
    );

    // 2. PLS
    let pls = export_playlist_content(
        PlaylistFileFormat::Pls,
        "电台",
        None,
        "static",
        &songs,
        ExportPathMode::Relative,
    )
    .unwrap();
    let p_pls = parse_playlist_content(&pls, None, None).unwrap();
    assert_eq!(p_pls.format, PlaylistFileFormat::Pls);
    assert_eq!(p_pls.entries.len(), 2);
    assert_eq!(p_pls.entries[0].artist.as_deref(), Some("HITA"));

    // 3. XSPF (with XML special characters `&`, `"`)
    let xspf = export_playlist_content(
        PlaylistFileFormat::Xspf,
        "A & B",
        None,
        "static",
        &songs,
        ExportPathMode::Relative,
    )
    .unwrap();
    let p_xspf = parse_playlist_content(&xspf, None, None).unwrap();
    assert_eq!(p_xspf.format, PlaylistFileFormat::Xspf);
    assert_eq!(p_xspf.name.as_deref(), Some("A & B"));
    assert_eq!(p_xspf.entries.len(), 2);
    assert_eq!(
        p_xspf.entries[1].title.as_deref(),
        Some("Hello, \"World\" & Stars")
    );
    assert_eq!(p_xspf.entries[1].artist.as_deref(), Some("COP & 洛天依"));

    // 4. CSV (Exportify/Chinese headers & quoted commas/quotes)
    let csv = export_playlist_content(
        PlaylistFileFormat::Csv,
        "导出表",
        None,
        "static",
        &songs,
        ExportPathMode::Relative,
    )
    .unwrap();
    let p_csv = parse_playlist_content(&csv, None, Some("export.csv")).unwrap();
    assert_eq!(p_csv.format, PlaylistFileFormat::Csv);
    assert_eq!(p_csv.entries.len(), 2);
    assert_eq!(
        p_csv.entries[1].title.as_deref(),
        Some("Hello, \"World\" & Stars")
    );

    let cn_csv = "歌名,歌手,专辑\n夜曲,周杰伦,十一月的萧邦\n";
    let p_cn = parse_playlist_content(cn_csv, None, None).unwrap();
    assert_eq!(p_cn.format, PlaylistFileFormat::Csv);
    assert_eq!(p_cn.entries[0].title.as_deref(), Some("夜曲"));
    assert_eq!(p_cn.entries[0].artist.as_deref(), Some("周杰伦"));
    assert_eq!(p_cn.entries[0].album.as_deref(), Some("十一月的萧邦"));
}

#[test]
fn parses_xspf_with_cdata_comments_and_self_closing_tags() {
    let raw = r#"<?xml version="1.0" encoding="UTF-8"?>
<playlist version="1" xmlns="http://xspf.org/ns/0/">
  <!-- <title>commented out</title> -->
  <title/>
  <title><![CDATA[Night & Rain]]></title>
  <trackList>
    <track>
      <location>music/rain.flac</location>
      <title/>
      <title>Rain &amp; &#x2605;</title>
      <creator><![CDATA[A & B]]></creator>
      <duration>123450</duration>
    </track>
  </trackList>
</playlist>"#;
    let parsed = parse_playlist_content(raw, None, Some("sample.xspf")).unwrap();
    assert_eq!(parsed.format, PlaylistFileFormat::Xspf);
    assert_eq!(parsed.name.as_deref(), Some("Night & Rain"));
    assert_eq!(parsed.entries.len(), 1);
    assert_eq!(
        parsed.entries[0].raw_path.as_deref(),
        Some("music/rain.flac")
    );
    assert_eq!(parsed.entries[0].title.as_deref(), Some("Rain & ★"));
    assert_eq!(parsed.entries[0].artist.as_deref(), Some("A & B"));
    assert_eq!(parsed.entries[0].duration_seconds, Some(123.45));
}
