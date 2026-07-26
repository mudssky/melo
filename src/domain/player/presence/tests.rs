use std::time::{Duration, Instant};

use super::ClientPresenceRegistry;

#[test]
fn hello_upserts_and_lists_by_recency() {
    let registry = ClientPresenceRegistry::with_limits(Duration::from_secs(60), 10);
    let t0 = Instant::now();
    registry.hello("a", Some("Alpha".into()), Some("local".into()), None, t0);
    registry.hello(
        "b",
        Some("Beta".into()),
        Some("remote".into()),
        Some("WebKit".into()),
        t0 + Duration::from_millis(5),
    );

    let list = registry.list(t0 + Duration::from_millis(10));
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].client_id, "b");
    assert_eq!(list[0].name.as_deref(), Some("Beta"));
    assert_eq!(list[1].client_id, "a");
}

#[test]
fn ttl_expires_stale_entries() {
    let registry = ClientPresenceRegistry::with_limits(Duration::from_secs(1), 10);
    let t0 = Instant::now();
    registry.hello("stale", None, None, None, t0);
    registry.hello("fresh", None, None, None, t0 + Duration::from_millis(500));

    let after = t0 + Duration::from_millis(1500);
    let list = registry.list(after);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].client_id, "fresh");
}

#[test]
fn touch_refreshes_without_creating() {
    let registry = ClientPresenceRegistry::with_limits(Duration::from_secs(60), 10);
    let t0 = Instant::now();
    registry.touch("ghost", t0);
    assert!(registry.is_empty(t0));

    registry.hello("real", None, None, None, t0);
    registry.touch("real", t0 + Duration::from_secs(30));
    let list = registry.list(t0 + Duration::from_secs(30));
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].last_seen_age_ms, 0);
}

#[test]
fn max_entries_evicts_oldest() {
    let registry = ClientPresenceRegistry::with_limits(Duration::from_secs(60), 2);
    let t0 = Instant::now();
    registry.hello("1", None, None, None, t0);
    registry.hello("2", None, None, None, t0 + Duration::from_millis(1));
    registry.hello("3", None, None, None, t0 + Duration::from_millis(2));
    let list = registry.list(t0 + Duration::from_millis(3));
    assert_eq!(list.len(), 2);
    assert!(list.iter().all(|item| item.client_id != "1"));
}
