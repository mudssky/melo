use tempfile::TempDir;

use super::{
    ConnectionMode, DesktopPrefs, DesktopPrefsState, OfflineCacheFormat, OfflineCacheQuality,
    RemoteServerProfile, load_from_path, save_to_path,
};

#[test]
fn desktop_prefs_defaults_to_close_to_tray_enabled_and_local_mode() {
    let prefs = DesktopPrefs::default();
    assert!(prefs.close_to_tray);
    assert_eq!(prefs.connection_mode, ConnectionMode::Local);
    assert!(prefs.remote_profiles.is_empty());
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
        ..DesktopPrefs::default()
    };
    save_to_path(&path, &updated).expect("save prefs");
    assert_eq!(load_from_path(&path), updated);

    // 损坏 JSON 回退默认配置，不 panic
    std::fs::write(&path, "{ invalid json").expect("corrupt file");
    assert_eq!(load_from_path(&path), DesktopPrefs::default());
}

#[test]
fn remote_profile_crud_and_delete_resets_active_mode() {
    let tmp = TempDir::new().expect("tempdir");
    let state = DesktopPrefsState::load_at(tmp.path().join("desktop.json"));

    let after_add = state
        .upsert_remote_profile(RemoteServerProfile {
            id: "ser8-home".to_string(),
            name: "ser8 家庭曲库".to_string(),
            base_url: "http://melo.internal/".to_string(),
            token: "test-token".to_string(),
            cache_quality: OfflineCacheQuality::High,
            cache_format: OfflineCacheFormat::M4a,
            max_auto_cache_bytes: 2 * 1024 * 1024 * 1024,
        })
        .expect("upsert profile");
    assert_eq!(after_add.remote_profiles.len(), 1);
    assert_eq!(
        after_add.remote_profiles[0].base_url,
        "http://melo.internal"
    );

    let after_switch = state
        .set_connection_mode(ConnectionMode::Remote, Some("ser8-home".to_string()))
        .expect("switch to remote");
    assert_eq!(after_switch.connection_mode, ConnectionMode::Remote);
    assert_eq!(after_switch.active_profile_id.as_deref(), Some("ser8-home"));

    // 删除当前激活 Profile 后应自动回退本机独立模式
    let after_del = state
        .delete_remote_profile("ser8-home")
        .expect("delete profile");
    assert_eq!(after_del.connection_mode, ConnectionMode::Local);
    assert!(after_del.active_profile_id.is_none());
    assert!(after_del.remote_profiles.is_empty());
}
