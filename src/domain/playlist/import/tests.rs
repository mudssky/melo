use sqlx::SqlitePool;

use super::{ImportMatchOptions, ImportMatchStatus, TrackMatchIndex, normalize_match_path};
use crate::domain::playlist::codec::PlaylistFileFormat;

async fn setup_pool() -> SqlitePool {
    let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
    sqlx::query(
        "CREATE TABLE artists (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL UNIQUE);
         CREATE TABLE songs (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            path TEXT NOT NULL UNIQUE,
            relative_path TEXT,
            audio_hash TEXT,
            title TEXT NOT NULL,
            artist_id INTEGER
         );",
    )
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query("INSERT INTO artists (id, name) VALUES (1, 'HITA'), (2, 'ilem & 洛天依')")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO songs (id, path, relative_path, audio_hash, title, artist_id) VALUES
         (10, '/mnt/data/MusicLibrary/VocaloidCN/赤伶 - HITA.flac', 'VocaloidCN/赤伶 - HITA.flac', 'flac-md5:aaa111', '赤伶', 1),
         (11, '/mnt/data/MusicLibrary/VocaloidCN/大氿歌 - ilem_洛天依.flac', 'VocaloidCN/大氿歌 - ilem_洛天依.flac', 'flac-md5:bbb222', '大氿歌', 2),
         (12, '/mnt/data/MusicLibrary/Pop/重复歌.mp3', 'Pop/重复歌.mp3', 'sample-sha256:ccc333', '重复歌', 1),
         (13, '/mnt/data/MusicLibrary/Rock/重复歌.mp3', 'Rock/重复歌.mp3', 'sample-sha256:ddd444', '重复歌', 1)",
    )
    .execute(&pool)
    .await
    .unwrap();
    pool
}

#[tokio::test]
async fn matches_windows_m3u8_automatically_and_reports_ambiguous_and_missing() {
    let pool = setup_pool().await;
    let index = TrackMatchIndex::load(&pool).await.unwrap();

    let m3u8 = "\
#EXTM3U\r\n\
D:\\BaiduSyncdisk\\MusicLibrary\\VocaloidCN\\赤伶 - HITA.flac\r\n\
D:\\BaiduSyncdisk\\MusicLibrary\\VocaloidCN\\大氿歌 - ilem_洛天依.mp3\r\n\
D:\\OldDrive\\Unknown\\重复歌.mp3\r\n\
D:\\OldDrive\\Missing\\不存在的歌.flac\r\n";

    let preview = index
        .preview_content(
            m3u8,
            Some(PlaylistFileFormat::M3u8),
            Some("VocaloidCN.m3u8"),
            &ImportMatchOptions::default(),
        )
        .unwrap();

    assert_eq!(preview.suggested_name, "VocaloidCN");
    assert_eq!(preview.total_entries, 4);
    assert_eq!(preview.matched_count, 2);
    assert_eq!(preview.ambiguous_count, 1);
    assert_eq!(preview.missing_count, 1);
    assert_eq!(preview.matched_song_ids, vec![10, 11]);

    // 第一条通过自动前缀剥离命中 relative_path
    assert_eq!(preview.entries[0].status, ImportMatchStatus::Matched);
    assert_eq!(preview.entries[0].match_tier.as_deref(), Some("path_remap"));
    // 第二条即使旧歌单是 .mp3、新曲库升级成 .flac，也能通过去扩展名 stem 匹配
    assert_eq!(preview.entries[1].status, ImportMatchStatus::Matched);
    assert_eq!(
        preview.entries[1].match_tier.as_deref(),
        Some("filename_stem")
    );
    // 第三条两个目录都有同名文件，标记为歧义并给出候选
    assert_eq!(preview.entries[2].status, ImportMatchStatus::Ambiguous);
    assert_eq!(preview.entries[2].candidates.len(), 2);
    // 第四条缺失
    assert_eq!(preview.entries[3].status, ImportMatchStatus::Missing);
}

#[tokio::test]
async fn matches_melo_json_by_audio_hash_and_csv_by_metadata() {
    let pool = setup_pool().await;
    let index = TrackMatchIndex::load(&pool).await.unwrap();

    let json = r#"{
        "schema_version": 1,
        "name": "指纹恢复测试",
        "songs": [
            {"title": "被改过名字", "path": "/moved/anywhere.flac", "audio_hash": "flac-md5:aaa111"}
        ]
    }"#;
    let p_json = index
        .preview_content(json, None, None, &ImportMatchOptions::default())
        .unwrap();
    assert_eq!(p_json.matched_count, 1);
    assert_eq!(p_json.entries[0].match_tier.as_deref(), Some("audio_hash"));
    assert_eq!(p_json.matched_song_ids, vec![10]);

    let csv = "歌名,歌手\n大氿歌,ilem 洛天依\n";
    let p_csv = index
        .preview_content(csv, None, Some("list.csv"), &ImportMatchOptions::default())
        .unwrap();
    assert_eq!(p_csv.matched_count, 1);
    assert_eq!(p_csv.entries[0].match_tier.as_deref(), Some("metadata"));
    assert_eq!(p_csv.matched_song_ids, vec![11]);
}

#[test]
fn normalizes_file_uri_with_percent_encoded_utf8() {
    let norm =
        normalize_match_path("file:///mnt/data/MusicLibrary/VocaloidCN/%E8%B5%A4%E4%BC%B6.flac");
    assert_eq!(norm, "/mnt/data/musiclibrary/vocaloidcn/赤伶.flac");
}
