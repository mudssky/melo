use std::sync::Arc;

use sea_orm::{ActiveModelTrait, Set};
use tempfile::tempdir;

use melo::core::config::settings::Settings;
use melo::core::db::bootstrap::DatabaseBootstrap;
use melo::core::db::connection::connect;
use melo::core::db::entities::songs;
use melo::core::model::player::{PlaybackState, QueueItem, RepeatMode};
use melo::domain::player::backend::NoopBackend;
use melo::domain::player::session_store::{PersistedPlayerSession, PlayerSessionStore};

/// 插入一首测试歌曲。
///
/// # 参数
/// - `db`：数据库连接
/// - `title`：标题
///
/// # 返回值
/// - `i64`：song_id
async fn insert_song(db: &sea_orm::DatabaseConnection, title: &str) -> i64 {
    songs::ActiveModel {
        path: Set(format!("tests/fixtures/{title}.mp3")),
        title: Set(title.to_string()),
        lyrics_source_kind: Set("none".to_string()),
        file_size: Set(1),
        file_mtime: Set(0),
        added_at: Set("0".to_string()),
        scanned_at: Set("0".to_string()),
        updated_at: Set("0".to_string()),
        ..Default::default()
    }
    .insert(db)
    .await
    .unwrap()
    .id
}

#[tokio::test]
async fn app_state_restores_last_session_from_store() {
    let temp = tempdir().unwrap();
    let db_path = temp.path().join("melo.db");
    let settings = Settings::for_test(db_path.clone());
    DatabaseBootstrap::new(&settings).init().await.unwrap();
    let db = connect(&settings).await.unwrap();
    let song_id = insert_song(&db, "Blue Bird").await;
    let store = Arc::new(PlayerSessionStore::new(db));

    store
        .save(&PersistedPlayerSession {
            playback_state: PlaybackState::Playing,
            queue_index: Some(0),
            position_seconds: Some(12.0),
            repeat_mode: RepeatMode::One,
            shuffle_enabled: true,
            queue: vec![QueueItem {
                song_id,
                path: "tests/fixtures/full_test.mp3".into(),
                title: "Blue Bird".into(),
                duration_seconds: Some(212.0),
            }],
        })
        .await
        .unwrap();

    let state = melo::daemon::app::AppState::with_backend_and_session_store(
        Arc::new(NoopBackend),
        store,
        settings,
    )
    .await
    .unwrap();

    let snapshot = state.player.snapshot().await;
    assert_eq!(snapshot.playback_state, "stopped");
    assert_eq!(snapshot.queue_len, 1);
    assert_eq!(snapshot.position_seconds, Some(12.0));
    assert_eq!(snapshot.repeat_mode, "one");
    assert!(snapshot.shuffle_enabled);
}

#[tokio::test]
async fn app_state_skips_restore_when_restore_last_session_disabled() {
    let temp = tempdir().unwrap();
    let db_path = temp.path().join("melo.db");
    let mut settings = Settings::for_test(db_path.clone());
    settings.player.restore_last_session = false;
    DatabaseBootstrap::new(&settings).init().await.unwrap();
    let db = connect(&settings).await.unwrap();
    let song_id = insert_song(&db, "Blue Bird").await;
    let store = Arc::new(PlayerSessionStore::new(db));

    store
        .save(&PersistedPlayerSession {
            playback_state: PlaybackState::Stopped,
            queue_index: Some(0),
            position_seconds: Some(12.0),
            repeat_mode: RepeatMode::All,
            shuffle_enabled: true,
            queue: vec![QueueItem {
                song_id,
                path: "tests/fixtures/full_test.mp3".into(),
                title: "Blue Bird".into(),
                duration_seconds: Some(212.0),
            }],
        })
        .await
        .unwrap();

    let state = melo::daemon::app::AppState::with_backend_and_session_store(
        Arc::new(NoopBackend),
        store,
        settings,
    )
    .await
    .unwrap();

    let snapshot = state.player.snapshot().await;
    assert_eq!(snapshot.queue_len, 0);
    assert_eq!(snapshot.position_seconds, None);
    assert_eq!(snapshot.repeat_mode, "off");
    assert!(!snapshot.shuffle_enabled);
}

#[tokio::test]
async fn flush_persisted_session_writes_current_queue() {
    let temp = tempdir().unwrap();
    let db_path = temp.path().join("melo.db");
    let settings = Settings::for_test(db_path.clone());
    DatabaseBootstrap::new(&settings).init().await.unwrap();
    let db = connect(&settings).await.unwrap();
    let song_id = insert_song(&db, "Flush").await;
    let store = Arc::new(PlayerSessionStore::new(db.clone()));

    let state = melo::daemon::app::AppState::with_backend_and_session_store(
        Arc::new(NoopBackend),
        Arc::clone(&store),
        settings,
    )
    .await
    .unwrap();

    state
        .player
        .append(QueueItem {
            song_id,
            path: "tests/fixtures/flush.mp3".into(),
            title: "Flush".into(),
            duration_seconds: Some(100.0),
        })
        .await
        .unwrap();
    state.player.set_repeat_mode(RepeatMode::All).await.unwrap();
    state.flush_persisted_session().await;

    let restored = store.load().await.unwrap().unwrap();
    assert_eq!(restored.queue.len(), 1);
    assert_eq!(restored.queue[0].song_id, song_id);
    assert_eq!(restored.repeat_mode, RepeatMode::All);
}
