use super::{EventBus, LibraryEvent, PlaylistEvent, PlaylistMutationAction};

#[test]
fn library_event_serializes_with_type_tag() {
    let event = LibraryEvent::ScanCompleted {
        queued_count: 3,
        source_label: "/music".to_string(),
    };
    let value = serde_json::to_value(&event).unwrap();
    assert_eq!(value["type"], "scan_completed");
    assert_eq!(value["queued_count"], 3);
    assert_eq!(value["source_label"], "/music");
}

#[test]
fn playlist_event_serializes_with_type_tag() {
    let event = PlaylistEvent::PlaylistMutated {
        name: "Favorites".to_string(),
        kind: "static".to_string(),
        action: PlaylistMutationAction::Created,
    };
    let value = serde_json::to_value(&event).unwrap();
    assert_eq!(value["type"], "playlist_mutated");
    assert_eq!(value["name"], "Favorites");
    assert_eq!(value["kind"], "static");
    assert_eq!(value["action"], "created");
}

#[tokio::test]
async fn publish_without_subscribers_is_zero_cost_drop() {
    let bus = EventBus::new();
    // 无接收端时 send 失败但不应 panic。
    bus.publish_library(LibraryEvent::SongUpdated { song_id: 1 });
    bus.publish_playlist(PlaylistEvent::PlaylistMutated {
        name: "x".to_string(),
        kind: "static".to_string(),
        action: PlaylistMutationAction::Deleted,
    });
}

#[tokio::test]
async fn subscribers_receive_published_events() {
    let bus = EventBus::new();
    let mut library_rx = bus.subscribe_library();
    let mut playlist_rx = bus.subscribe_playlist();

    bus.publish_library(LibraryEvent::ScanCompleted {
        queued_count: 2,
        source_label: "dir".to_string(),
    });
    bus.publish_playlist(PlaylistEvent::PlaylistMutated {
        name: "A".to_string(),
        kind: "static".to_string(),
        action: PlaylistMutationAction::Added,
    });

    let library = library_rx.recv().await.unwrap();
    assert_eq!(
        library,
        LibraryEvent::ScanCompleted {
            queued_count: 2,
            source_label: "dir".to_string(),
        }
    );

    let playlist = playlist_rx.recv().await.unwrap();
    assert_eq!(
        playlist,
        PlaylistEvent::PlaylistMutated {
            name: "A".to_string(),
            kind: "static".to_string(),
            action: PlaylistMutationAction::Added,
        }
    );
}
