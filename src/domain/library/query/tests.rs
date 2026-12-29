use super::{SortOrder, TrackSortBy, build_song_order_sql};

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
}
