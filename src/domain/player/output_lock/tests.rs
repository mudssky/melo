use std::time::{Duration, Instant};

use crate::domain::player::output_lock::{OutputLockError, OutputLockRegistry};

#[test]
fn acquire_blocks_other_client_until_release() {
    let registry = OutputLockRegistry::new();
    let now = Instant::now();
    let ttl = Duration::from_secs(30);
    registry
        .acquire("a", Some("Alice".into()), now, ttl, true)
        .unwrap();
    let err = registry.acquire("b", None, now, ttl, true).unwrap_err();
    match err {
        OutputLockError::HeldByOther { holder, .. } => {
            assert_eq!(holder.client_id, "a");
            assert_eq!(holder.name.as_deref(), Some("Alice"));
        }
        other => panic!("unexpected {other:?}"),
    }
    registry.release("a", now, true).unwrap();
    registry.acquire("b", None, now, ttl, true).unwrap();
}

#[test]
fn ensure_controller_requires_holder_when_client_id_present() {
    let registry = OutputLockRegistry::new();
    let now = Instant::now();
    let err = registry.ensure_controller(Some("a"), now, 30).unwrap_err();
    assert!(matches!(
        err,
        OutputLockError::NotController { holder: None, .. }
    ));

    registry
        .acquire("a", None, now, Duration::from_secs(30), true)
        .unwrap();
    registry.ensure_controller(Some("a"), now, 30).unwrap();
    assert!(matches!(
        registry.ensure_controller(Some("b"), now, 30),
        Err(OutputLockError::NotController {
            holder: Some(_),
            ..
        })
    ));
}

#[test]
fn ensure_skips_when_ttl_zero_or_legacy_no_client_id() {
    let registry = OutputLockRegistry::new();
    let now = Instant::now();
    registry.ensure_controller(Some("a"), now, 0).unwrap();
    registry.ensure_controller(None, now, 30).unwrap();
}

#[test]
fn heartbeat_renews_and_ttl_expiry_frees_lock() {
    let registry = OutputLockRegistry::new();
    let t0 = Instant::now();
    let ttl = Duration::from_secs(10);
    registry.acquire("a", None, t0, ttl, true).unwrap();
    let t1 = t0 + Duration::from_secs(5);
    let view = registry.heartbeat("a", t1, ttl, true).unwrap();
    assert!(view.expires_in_ms.unwrap() > 5_000);

    let t_expired = t1 + Duration::from_secs(11);
    registry
        .ensure_controller(Some("b"), t_expired, 30)
        .unwrap_err();
    // 过期后 B 可 acquire
    registry.acquire("b", None, t_expired, ttl, true).unwrap();
}

#[test]
fn steal_respects_allow_flag() {
    let registry = OutputLockRegistry::new();
    let now = Instant::now();
    let ttl = Duration::from_secs(30);
    registry.acquire("a", None, now, ttl, false).unwrap();
    let err = registry.steal("b", None, now, ttl, false).unwrap_err();
    assert!(matches!(err, OutputLockError::StealForbidden { .. }));
    let view = registry
        .steal("b", Some("Bob".into()), now, ttl, true)
        .unwrap();
    assert_eq!(view.holder.unwrap().client_id, "b");
}
