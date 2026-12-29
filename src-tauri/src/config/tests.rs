use tempfile::TempDir;

use super::{DesktopPrefs, load_from_path, save_to_path};

#[test]
fn desktop_prefs_defaults_to_close_to_tray_enabled() {
    let prefs = DesktopPrefs::default();
    assert!(prefs.close_to_tray);
}

#[test]
fn desktop_prefs_roundtrip_and_missing_fallback() {
    let tmp = TempDir::new().expect("tempdir");
    let path = tmp.path().join("nested").join("desktop.json");

    // 缺失文件回退默认配置
    assert_eq!(load_from_path(&path), DesktopPrefs::default());

    // 写入并回读
    let updated = DesktopPrefs {
        close_to_tray: false,
    };
    save_to_path(&path, &updated).expect("save prefs");
    assert_eq!(load_from_path(&path), updated);

    // 损坏 JSON 回退默认配置，不 panic
    std::fs::write(&path, "{ invalid json").expect("corrupt file");
    assert_eq!(load_from_path(&path), DesktopPrefs::default());
}
