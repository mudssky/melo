use tempfile::TempDir;

use super::{
    AutoCacheMode, ConnectionMode, DesktopPrefs, DesktopPrefsState, OfflineCacheFormat,
    OfflineCacheQuality, RemoteServerProfile, WindowBounds, WindowPosition, default_cache_policy,
    load_from_path, save_to_path,
};

#[test]
fn desktop_prefs_defaults_to_close_to_tray_enabled_and_local_mode() {
    let prefs = DesktopPrefs::default();
    assert!(prefs.close_to_tray);
    assert_eq!(prefs.connection_mode, ConnectionMode::Local);
    assert_eq!(prefs.auto_cache_mode, AutoCacheMode::Auto);
    assert!(prefs.remote_profiles.is_empty());

    let (quality, format, max_bytes) = default_cache_policy();
    assert_eq!(quality, OfflineCacheQuality::Original);
    assert_eq!(format, OfflineCacheFormat::Original);
    assert_eq!(max_bytes, 2 * 1024 * 1024 * 1024);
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
            id: "home-nas".to_string(),
            name: "家庭 NAS 曲库".to_string(),
            base_url: "http://melo.internal/".to_string(),
            token: "test-token".to_string(),
            cache_quality: OfflineCacheQuality::High,
            cache_format: OfflineCacheFormat::M4a,
            max_auto_cache_bytes: 2 * 1024 * 1024 * 1024,
            auto_cache_mode: AutoCacheMode::Auto,
        })
        .expect("upsert profile");
    assert_eq!(after_add.remote_profiles.len(), 1);
    assert_eq!(
        after_add.remote_profiles[0].base_url,
        "http://melo.internal"
    );

    let after_mode = state
        .set_auto_cache_mode(Some("home-nas"), AutoCacheMode::Manual)
        .expect("set profile auto_cache_mode");
    assert_eq!(
        after_mode.remote_profiles[0].auto_cache_mode,
        AutoCacheMode::Manual
    );

    let after_switch = state
        .set_connection_mode(ConnectionMode::Remote, Some("home-nas".to_string()))
        .expect("switch to remote");
    assert_eq!(after_switch.connection_mode, ConnectionMode::Remote);
    assert_eq!(after_switch.active_profile_id.as_deref(), Some("home-nas"));

    // 删除当前激活 Profile 后应自动回退本机独立模式
    let after_del = state
        .delete_remote_profile("home-nas")
        .expect("delete profile");
    assert_eq!(after_del.connection_mode, ConnectionMode::Local);
    assert!(after_del.active_profile_id.is_none());
    assert!(after_del.remote_profiles.is_empty());
}

#[test]
fn desktop_prefs_lyrics_bounds_roundtrip_and_legacy_compat() {
    let tmp = TempDir::new().expect("tempdir");
    let path = tmp.path().join("desktop.json");

    // 旧版 desktop.json 仅含 lyrics_position、不含 lyrics_bounds 时应无损反序列化
    std::fs::write(
        &path,
        r#"{"close_to_tray":true,"lyrics_position":{"x":300,"y":780}}"#,
    )
    .expect("write legacy json");
    let legacy = load_from_path(&path);
    assert_eq!(
        legacy.lyrics_position,
        Some(WindowPosition { x: 300, y: 780 })
    );
    assert!(legacy.lyrics_bounds.is_none());

    // 保存 lyrics_bounds 应原子持久化并同步回写 lyrics_position
    let state = DesktopPrefsState::load_at(path.clone());
    let bounds = WindowBounds {
        x: 420,
        y: 860,
        width: 640,
        height: 128,
    };
    state
        .save_lyrics_bounds(bounds)
        .expect("save lyrics bounds");
    let reloaded = load_from_path(&path);
    assert_eq!(reloaded.lyrics_bounds, Some(bounds));
    assert_eq!(
        reloaded.lyrics_position,
        Some(WindowPosition { x: 420, y: 860 })
    );
}
