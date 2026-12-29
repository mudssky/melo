use crate::cli::db_query::{
    DEFAULT_QUERY_LIMIT, MAX_QUERY_LIMIT, execute_readonly_query, normalize_limit,
    validate_readonly_select,
};
use crate::core::config::settings::Settings;
use crate::core::db::bootstrap::DatabaseBootstrap;
use tempfile::tempdir;

#[test]
fn validate_accepts_simple_select() {
    validate_readonly_select("SELECT id, title FROM songs").unwrap();
}

#[test]
fn validate_accepts_with_and_union() {
    validate_readonly_select(
        "WITH recent AS (SELECT id FROM songs) SELECT id FROM recent UNION SELECT 1",
    )
    .unwrap();
}

#[test]
fn validate_rejects_empty_sql() {
    let err = validate_readonly_select("   ").unwrap_err().to_string();
    assert!(err.contains("empty"));
}

#[test]
fn validate_rejects_insert_update_delete_drop() {
    for sql in [
        "INSERT INTO songs (title) VALUES ('x')",
        "UPDATE songs SET title = 'x'",
        "DELETE FROM songs",
        "DROP TABLE songs",
        "CREATE TABLE evil (id INTEGER)",
        "ALTER TABLE songs ADD COLUMN evil TEXT",
        "ATTACH DATABASE 'evil.db' AS evil",
        "PRAGMA writable_schema = 1",
    ] {
        let err = validate_readonly_select(sql)
            .expect_err("destructive SQL must be rejected")
            .to_string();
        assert!(
            err.contains("only SELECT")
                || err.contains("invalid SQL")
                || err.contains("non-select"),
            "sql={sql}, err={err}"
        );
    }
}

#[test]
fn validate_rejects_multi_statement_injection() {
    let err = validate_readonly_select("SELECT 1; DROP TABLE songs")
        .unwrap_err()
        .to_string();
    assert!(err.contains("single SELECT"));
}

#[test]
fn validate_rejects_for_update() {
    let err = validate_readonly_select("SELECT id FROM songs FOR UPDATE")
        .unwrap_err()
        .to_string();
    assert!(err.contains("locking") || err.contains("FOR") || err.contains("invalid SQL"));
}

#[test]
fn normalize_limit_rejects_zero_and_caps_max() {
    assert!(normalize_limit(0).is_err());
    assert_eq!(normalize_limit(1).unwrap(), 1);
    assert_eq!(
        normalize_limit(DEFAULT_QUERY_LIMIT).unwrap(),
        DEFAULT_QUERY_LIMIT
    );
    assert_eq!(
        normalize_limit(MAX_QUERY_LIMIT + 50).unwrap(),
        MAX_QUERY_LIMIT
    );
}

#[tokio::test]
async fn execute_query_respects_limit_and_returns_rows() {
    let temp = tempdir().unwrap();
    let db_path = temp.path().join("melo.db");
    let settings = Settings::for_test(db_path.clone());
    DatabaseBootstrap::new(&settings).init().await.unwrap();

    let pool = crate::core::db::connection::connect(&settings)
        .await
        .unwrap();
    let artist_id = sqlx::query(
        "INSERT INTO artists (name, sort_name, search_name, created_at, updated_at) VALUES ('Aimer', 'Aimer', 'aimer', '1', '1')",
    )
    .execute(&pool)
    .await
    .unwrap()
    .last_insert_rowid();
    let album_id = sqlx::query(
        "INSERT INTO albums (title, album_artist_id, year, source_dir, created_at, updated_at) VALUES ('Brave Shine', ?, 2015, NULL, '1', '1')",
    )
    .bind(artist_id)
    .execute(&pool)
    .await
    .unwrap()
    .last_insert_rowid();
    for title in ["One", "Two", "Three"] {
        sqlx::query(
            "INSERT INTO songs (path, title, artist_id, album_id, track_no, disc_no, duration_seconds, genre, lyrics, lyrics_source_kind, lyrics_source_path, lyrics_format, lyrics_updated_at, format, bitrate, sample_rate, bit_depth, channels, file_size, file_mtime, added_at, scanned_at, updated_at)
             VALUES (?, ?, ?, ?, 1, 1, 180.0, NULL, NULL, 'none', NULL, NULL, NULL, 'flac', NULL, NULL, NULL, NULL, 0, 0, '1', '1', '1')",
        )
        .bind(format!("/tmp/{title}.flac"))
        .bind(title)
        .bind(artist_id)
        .bind(album_id)
        .execute(&pool)
        .await
        .unwrap();
    }
    pool.close().await;

    let result = execute_readonly_query(&db_path, "SELECT title FROM songs ORDER BY title", 2)
        .await
        .unwrap();
    assert_eq!(result["count"], 2);
    assert_eq!(result["truncated"], true);
    assert_eq!(result["rows"][0]["title"], "One");
    assert_eq!(result["rows"][1]["title"], "Three");
}
