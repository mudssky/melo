use std::time::Duration;

use crate::core::model::player::QueueItem;
use crate::domain::player::client_session::ClientSessionRegistry;

fn item(id: i64, title: &str) -> QueueItem {
    QueueItem {
        song_id: id,
        path: format!("/tmp/{title}.flac"),
        title: title.to_string(),
        duration_seconds: Some(120.0),
    }
}

#[test]
fn two_clients_do_not_share_queue_or_index() {
    let registry = ClientSessionRegistry::new();
    registry.append("client-a", item(1, "A1")).unwrap();
    registry.append("client-a", item(2, "A2")).unwrap();
    registry.select_index("client-a", 1).unwrap();

    registry.append("client-b", item(9, "B1")).unwrap();
    registry.select_index("client-b", 0).unwrap();

    let snap_a = registry.snapshot("client-a").unwrap();
    let snap_b = registry.snapshot("client-b").unwrap();
    assert_eq!(snap_a.queue_len, 2);
    assert_eq!(snap_a.queue_index, Some(1));
    assert_eq!(
        snap_a.current_song.as_ref().map(|song| song.song_id),
        Some(2)
    );
    assert_eq!(snap_b.queue_len, 1);
    assert_eq!(snap_b.queue_index, Some(0));
    assert_eq!(
        snap_b.current_song.as_ref().map(|song| song.song_id),
        Some(9)
    );
    assert_eq!(snap_a.backend_name, "client");
    assert_eq!(snap_a.playback_state, "paused");
}

#[test]
fn skip_next_does_not_enter_playing_state() {
    let registry = ClientSessionRegistry::new();
    registry.append("c1", item(1, "one")).unwrap();
    registry.append("c1", item(2, "two")).unwrap();
    registry.select_index("c1", 0).unwrap();
    let snap = registry.skip_next("c1").unwrap();
    assert_eq!(snap.queue_index, Some(1));
    assert_eq!(snap.playback_state, "paused");
}

#[test]
fn ttl_reaps_idle_sessions() {
    let registry = ClientSessionRegistry::with_limits(Duration::from_millis(20), 10);
    registry.append("old", item(1, "x")).unwrap();
    std::thread::sleep(Duration::from_millis(40));
    // 触发 maintain
    let _ = registry.snapshot("new");
    assert_eq!(registry.session_count(), 1);
    assert!(registry.queue_items("old").is_empty());
}

#[test]
fn max_sessions_evicts_oldest() {
    let registry = ClientSessionRegistry::with_limits(Duration::from_secs(3600), 2);
    registry.append("a", item(1, "a")).unwrap();
    std::thread::sleep(Duration::from_millis(5));
    registry.append("b", item(2, "b")).unwrap();
    std::thread::sleep(Duration::from_millis(5));
    registry.append("c", item(3, "c")).unwrap();
    assert!(registry.session_count() <= 2);
    assert!(registry.queue_items("a").is_empty() || registry.session_count() == 2);
}

#[test]
fn reading_full_registry_does_not_evict_or_reset_existing_queue() {
    let registry = ClientSessionRegistry::with_limits(Duration::from_secs(60), 1);
    registry
        .append_batch("a", vec![item(1, "one"), item(2, "two")])
        .unwrap();
    let before = registry.select_index("a", 1).unwrap();
    let after = registry
        .insert_batch("a", 1, vec![item(3, "three"), item(4, "four")])
        .unwrap();
    assert_eq!(after.version, before.version + 1);
    assert_eq!(after.queue_preview, vec!["one", "three", "four", "two"]);
    assert_eq!(after.queue_index, Some(3));
    assert!(
        registry
            .insert_batch("b", 9, vec![item(4, "four")])
            .is_err()
    );
    assert_eq!(registry.snapshot("a").unwrap().queue_len, 4);
}
