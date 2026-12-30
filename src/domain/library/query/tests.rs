use super::{SortOrder, TrackSortBy, build_song_order_sql, build_song_search_sql};
use crate::domain::playlist::query::SmartQuery;

#[test]
fn parses_sort_enums_and_produces_deterministic_sql() {
    assert_eq!(
        TrackSortBy::parse_str("added_at"),
        Some(TrackSortBy::AddedAt)
    );
    assert_eq!(
        TrackSortBy::parse_str("file_mtime"),
        Some(TrackSortBy::FileMtime)
    );
    assert_eq!(TrackSortBy::parse_str("rating"), Some(TrackSortBy::Rating));
    assert_eq!(TrackSortBy::parse_str("bpm"), Some(TrackSortBy::Bpm));
    assert_eq!(TrackSortBy::parse_str("unknown"), None);

    assert_eq!(SortOrder::parse_str("asc"), Some(SortOrder::Asc));
    assert_eq!(SortOrder::parse_str("DESC"), Some(SortOrder::Desc));
    assert_eq!(SortOrder::parse_str("random"), None);

    assert_eq!(
        build_song_order_sql(TrackSortBy::AddedAt, SortOrder::Desc),
        "songs.added_at DESC, songs.id DESC"
    );
    assert!(
        build_song_order_sql(TrackSortBy::Rating, SortOrder::Desc)
            .contains("songs.is_favorite DESC")
    );
    assert!(
        build_song_order_sql(TrackSortBy::Artist, SortOrder::Asc).contains("artists.name IS NULL")
    );
    assert!(build_song_order_sql(TrackSortBy::Bpm, SortOrder::Desc).contains("songs.bpm DESC"));
}

#[test]
fn smart_query_parses_extended_tags_bpm_custom_fields_and_builds_sql() {
    let q = SmartQuery::parse(
        "tag:Vtuber tag:语言/日语 -tag:形式/伴奏 bpm:130..200 lang:jp grouping:Vtuber format:FLAC field.vtubername:AZKi year:2019",
    )
    .unwrap();
    assert_eq!(q.include_tags, vec!["Vtuber", "语言/日语"]);
    assert_eq!(q.exclude_tags, vec!["形式/伴奏"]);
    assert_eq!(q.min_bpm, Some(130));
    assert_eq!(q.max_bpm, Some(200));
    assert_eq!(q.language.as_deref(), Some("jp"));
    assert_eq!(q.grouping.as_deref(), Some("Vtuber"));
    assert_eq!(q.format.as_deref(), Some("flac"));
    assert_eq!(
        q.custom_fields,
        vec![("vtubername".to_string(), "AZKi".to_string())]
    );
    assert_eq!(q.year_start, Some(2019));
    assert_eq!(q.year_end, Some(2019));

    let (where_sql, params) = build_song_search_sql(&q);
    assert!(where_sql.contains("COALESCE(songs.year, albums.year)"));
    assert!(where_sql.contains("songs.bpm >= ?"));
    assert!(where_sql.contains("songs.bpm <= ?"));
    assert!(where_sql.contains("EXISTS (SELECT 1 FROM song_tags"));
    assert!(where_sql.contains("NOT EXISTS (SELECT 1 FROM song_tags"));
    assert!(where_sql.contains("song_custom_fields"));
    assert!(params.contains(&"vtuber/%".to_string()));
    assert!(params.contains(&"vtubername".to_string()));
}

#[test]
fn smart_query_parses_explicit_lyrics_and_lrc_filters() {
    let q = SmartQuery::parse("artist:周杰伦 lyrics:故事的小黄花 lrc:飘着").unwrap();
    assert_eq!(q.artist.as_deref(), Some("周杰伦"));
    assert_eq!(q.lyrics, vec!["故事的小黄花", "飘着"]);

    let (where_sql, params) = build_song_search_sql(&q);
    assert!(where_sql.contains("SELECT rowid FROM songs_fts WHERE lyrics LIKE ?"));
    assert!(
        where_sql.contains("COALESCE(NULLIF(songs.lyrics_plain, ''), songs.lyrics, '') LIKE ?")
    );
    assert!(params.contains(&"%故事的小黄花%".to_string()));
    assert!(params.contains(&"%飘着%".to_string()));
}
