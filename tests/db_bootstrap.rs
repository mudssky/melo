use melo::core::config::settings::Settings;
use melo::core::db::bootstrap::DatabaseBootstrap;
use melo::core::db::connection::connect;
use sqlx::Row;
use tempfile::tempdir;

#[tokio::test]
async fn db_init_runs_sqlx_migrations_with_wal_and_fts5() {
    let temp = tempdir().unwrap();
    let db_path = temp.path().join("melo.db");

    let settings = Settings::for_test(db_path.clone());
    DatabaseBootstrap::new(&settings).init().await.unwrap();

    let pool = connect(&settings).await.unwrap();
    let journal_mode: String = sqlx::query_scalar("PRAGMA journal_mode")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(journal_mode.to_ascii_lowercase(), "wal");

    let tables: Vec<String> =
        sqlx::query_scalar("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
            .fetch_all(&pool)
            .await
            .unwrap();

    assert!(tables.contains(&"artists".to_string()));
    assert!(tables.contains(&"albums".to_string()));
    assert!(tables.contains(&"songs".to_string()));
    assert!(tables.contains(&"songs_fts".to_string()));
    assert!(tables.contains(&"playlists".to_string()));
    assert!(tables.contains(&"playlist_entries".to_string()));
    assert!(tables.contains(&"artwork_refs".to_string()));
    assert!(tables.contains(&"player_sessions".to_string()));
    assert!(tables.contains(&"player_session_items".to_string()));
    assert!(tables.contains(&"play_history".to_string()));
    assert!(tables.contains(&"_sqlx_migrations".to_string()));

    let rows = sqlx::query("PRAGMA table_info(playlists)")
        .fetch_all(&pool)
        .await
        .unwrap();
    let playlist_columns: Vec<String> = rows
        .into_iter()
        .map(|row| row.try_get::<String, _>("name").unwrap())
        .collect();

    assert!(playlist_columns.contains(&"kind".to_string()));
    assert!(playlist_columns.contains(&"source_kind".to_string()));
    assert!(playlist_columns.contains(&"source_key".to_string()));
    assert!(playlist_columns.contains(&"visible".to_string()));
    assert!(playlist_columns.contains(&"expires_at".to_string()));
    assert!(playlist_columns.contains(&"last_activated_at".to_string()));
}

#[tokio::test]
async fn db_init_creates_missing_parent_directory_before_connecting() {
    let temp = tempdir().unwrap();
    let db_path = temp.path().join("nested/runtime/melo.db");
    assert!(!db_path.parent().unwrap().exists());

    let settings = Settings::for_test(db_path.clone());
    DatabaseBootstrap::new(&settings).init().await.unwrap();

    assert!(db_path.parent().unwrap().exists());
    assert!(db_path.exists());
}
