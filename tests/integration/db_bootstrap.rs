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

/// 在已有外部内容索引与歌单数据上升级，确保重建后旧数据和触发器均可用。
#[tokio::test]
async fn upgrade_populated_v2_index_preserves_members_and_rebuilds_search() {
    let temp = tempdir().unwrap();
    let settings = Settings::for_test(temp.path().join("old.db"));
    let pool = connect(&settings).await.unwrap();
    sqlx::raw_sql(include_str!(
        "../../migrations/sqlite/20261229000001_initial.sql"
    ))
    .execute(&pool)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!(
        "../../migrations/sqlite/20261229000002_library_roots.sql"
    ))
    .execute(&pool)
    .await
    .unwrap();
    sqlx::raw_sql("INSERT INTO songs(path,title,added_at,scanned_at,updated_at) VALUES('sample.mp3','原有歌曲','0','0','0');
        INSERT INTO playlists(name,created_at,updated_at) VALUES('old','0','0');
        INSERT INTO playlist_entries(playlist_id,song_id,position,added_at) VALUES(1,1,0,'0');").execute(&pool).await.unwrap();
    sqlx::raw_sql(include_str!(
        "../../migrations/sqlite/20261229000003_library_indexes.sql"
    ))
    .execute(&pool)
    .await
    .unwrap();
    for term in ["原有歌曲", "变更曲目"] {
        let id:i64=sqlx::query_scalar("SELECT song_id FROM playlist_entries JOIN songs_fts ON songs_fts.rowid=playlist_entries.song_id WHERE songs_fts MATCH ?").bind(term).fetch_one(&pool).await.unwrap();
        assert_eq!(id, 1);
        sqlx::query("UPDATE songs SET title='变更曲目' WHERE id=1")
            .execute(&pool)
            .await
            .unwrap();
    }
    sqlx::query("INSERT INTO songs_fts(songs_fts,rank) VALUES('integrity-check',1)")
        .execute(&pool)
        .await
        .unwrap();
}
