use sea_orm::{ActiveModelTrait, Set};
use tempfile::tempdir;

use crate::core::config::settings::Settings;
use crate::core::db::bootstrap::DatabaseBootstrap;
use crate::core::db::connection::connect;
use crate::core::db::entities::songs;
use crate::core::model::player::{PlaybackState, QueueItem, RepeatMode};
use crate::domain::player::session_store::{PersistedPlayerSession, PlayerSessionStore};

fn item(song_id: i64, title: &str) -> QueueItem {
    QueueItem {
        song_id,
        path: format!("tests/fixtures/{title}.mp3"),
        title: title.to_string(),
        duration_seconds: Some(212.0),
    }
}

/// 向测试库插入一首可被 session 校验通过的歌曲。
///
/// # 参数
/// - `db`：数据库连接
/// - `title`：歌曲标题
///
/// # 返回值
/// - `i64`：插入后的 song_id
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
async fn session_store_round_trips_queue_index_position_and_modes() {
    let temp = tempdir().unwrap();
    let db_path = temp.path().join("melo.db");
    let settings = Settings::for_test(db_path.clone());
    DatabaseBootstrap::new(&settings).init().await.unwrap();
    let db = connect(&settings).await.unwrap();
    let one = insert_song(&db, "One").await;
    let two = insert_song(&db, "Two").await;
    let store = PlayerSessionStore::new(db);

    let session = PersistedPlayerSession {
        playback_state: PlaybackState::Stopped,
        queue_index: Some(1),
        position_seconds: Some(48.5),
        repeat_mode: RepeatMode::All,
        shuffle_enabled: true,
        queue: vec![item(one, "One"), item(two, "Two")],
    };

    store.save(&session).await.unwrap();
    let restored = store.load().await.unwrap().unwrap();

    assert_eq!(restored.playback_state, PlaybackState::Stopped);
    assert_eq!(restored.queue_index, Some(1));
    assert_eq!(restored.position_seconds, Some(48.5));
    assert_eq!(restored.repeat_mode, RepeatMode::All);
    assert!(restored.shuffle_enabled);
    assert_eq!(restored.queue.len(), 2);
    assert_eq!(restored.queue[1].title, "Two");
}

#[tokio::test]
async fn position_only_changes_under_one_second_do_not_force_write() {
    let temp = tempdir().unwrap();
    let db_path = temp.path().join("melo.db");
    let settings = Settings::for_test(db_path.clone());
    DatabaseBootstrap::new(&settings).init().await.unwrap();
    let db = connect(&settings).await.unwrap();
    let store = PlayerSessionStore::new(db);

    let before = PersistedPlayerSession {
        playback_state: PlaybackState::Playing,
        queue_index: Some(0),
        position_seconds: Some(10.0),
        repeat_mode: RepeatMode::Off,
        shuffle_enabled: false,
        queue: vec![item(1, "One")],
    };
    let after = PersistedPlayerSession {
        playback_state: PlaybackState::Playing,
        queue_index: Some(0),
        position_seconds: Some(10.4),
        repeat_mode: RepeatMode::Off,
        shuffle_enabled: false,
        queue: vec![item(1, "One")],
    };

    assert!(!store.should_persist(Some(&before), &after));
}

#[tokio::test]
async fn mode_changes_force_persist() {
    let temp = tempdir().unwrap();
    let db_path = temp.path().join("melo.db");
    let settings = Settings::for_test(db_path.clone());
    DatabaseBootstrap::new(&settings).init().await.unwrap();
    let db = connect(&settings).await.unwrap();
    let store = PlayerSessionStore::new(db);

    let before = PersistedPlayerSession {
        playback_state: PlaybackState::Playing,
        queue_index: Some(0),
        position_seconds: Some(10.0),
        repeat_mode: RepeatMode::Off,
        shuffle_enabled: false,
        queue: vec![item(1, "One")],
    };
    let after = PersistedPlayerSession {
        playback_state: PlaybackState::Playing,
        queue_index: Some(0),
        position_seconds: Some(10.0),
        repeat_mode: RepeatMode::One,
        shuffle_enabled: true,
        queue: vec![item(1, "One")],
    };

    assert!(store.should_persist(Some(&before), &after));
}

#[tokio::test]
async fn load_filters_missing_songs_and_rewrites_queue_index() {
    let temp = tempdir().unwrap();
    let db_path = temp.path().join("melo.db");
    let settings = Settings::for_test(db_path.clone());
    DatabaseBootstrap::new(&settings).init().await.unwrap();
    let db = connect(&settings).await.unwrap();
    let keep = insert_song(&db, "Keep").await;
    let store = PlayerSessionStore::new(db);

    store
        .save(&PersistedPlayerSession {
            playback_state: PlaybackState::Stopped,
            queue_index: Some(1),
            position_seconds: Some(33.0),
            repeat_mode: RepeatMode::All,
            shuffle_enabled: false,
            queue: vec![
                item(999_001, "Gone"),
                item(keep, "Keep"),
                item(999_002, "AlsoGone"),
            ],
        })
        .await
        .unwrap();

    let restored = store.load().await.unwrap().unwrap();
    assert_eq!(restored.queue.len(), 1);
    assert_eq!(restored.queue[0].song_id, keep);
    assert_eq!(restored.queue_index, Some(0));
    assert_eq!(restored.position_seconds, Some(33.0));
    assert_eq!(restored.repeat_mode, RepeatMode::All);

    let integrity = store.check_integrity().await.unwrap();
    // integrity 检查原始会话（含缺失曲目）
    assert!(integrity.present);
    assert!(!integrity.ok);
    assert_eq!(integrity.missing_song_ids, vec![999_001, 999_002]);
}

#[tokio::test]
async fn integrity_reports_empty_session_as_ok() {
    let temp = tempdir().unwrap();
    let db_path = temp.path().join("melo.db");
    let settings = Settings::for_test(db_path.clone());
    DatabaseBootstrap::new(&settings).init().await.unwrap();
    let db = connect(&settings).await.unwrap();
    let store = PlayerSessionStore::new(db);

    let integrity = store.check_integrity().await.unwrap();
    assert!(!integrity.present);
    assert!(integrity.ok);
}
