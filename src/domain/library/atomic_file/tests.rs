// Synced from modules/modules/filelock/rust; edit upstream and re-sync.
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use super::{
    TempFileGuard, build_sibling_temp_path, create_sibling_copy_with_guard, write_bytes_atomic,
};

static TEST_DIR_SEQ: AtomicU64 = AtomicU64::new(0);

fn make_temp_dir(prefix: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = TEST_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "module-kit-{prefix}-{}-{nanos}-{seq}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn temp_file_guard_cleans_up_unless_disarmed() {
    let dir = make_temp_dir("guard");
    let auto_clean = dir.join("drop_me.tmp");
    fs::write(&auto_clean, b"temp").unwrap();
    {
        let _guard = TempFileGuard::new(auto_clean.clone());
    }
    assert!(!auto_clean.exists());

    let keep = dir.join("keep_me.tmp");
    fs::write(&keep, b"persisted").unwrap();
    {
        let mut guard = TempFileGuard::new(keep.clone());
        guard.disarm();
    }
    assert!(keep.exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn build_sibling_temp_path_preserves_extension_and_parent() {
    let target = PathBuf::from("/tmp/example/song.flac");
    let tmp = build_sibling_temp_path(&target, "melo");
    assert_eq!(tmp.parent(), target.parent());
    assert_eq!(tmp.extension().and_then(|e| e.to_str()), Some("flac"));
}

#[test]
fn write_bytes_atomic_and_sibling_copy_work_cleanly() {
    let dir = make_temp_dir("atomic");
    let target = dir.join("nested").join("config.toml");

    write_bytes_atomic(&target, b"version = 1\n").unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"version = 1\n");

    write_bytes_atomic(&target, b"version = 2\n").unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"version = 2\n");

    let (copy_path, mut guard) = create_sibling_copy_with_guard(&target, "edit").unwrap();
    assert!(copy_path.is_file());
    assert_eq!(fs::read(&copy_path).unwrap(), b"version = 2\n");
    fs::write(&copy_path, b"version = 3\n").unwrap();
    fs::rename(&copy_path, &target).unwrap();
    guard.disarm();
    assert_eq!(fs::read(&target).unwrap(), b"version = 3\n");

    let _ = fs::remove_dir_all(&dir);
}
