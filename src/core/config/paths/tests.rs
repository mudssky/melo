use std::path::{Path, PathBuf};

use super::{
    default_config_path, default_covers_dir, default_database_path, default_melo_root,
    resolve_from_config_dir,
};

/// 构造当前宿主上的“绝对路径”样例，避免把 Windows 盘符硬编码进跨平台单测。
///
/// # 参数
/// - `segments`：路径段
///
/// # 返回值
/// - `PathBuf`：宿主绝对路径
fn host_absolute(segments: &[&str]) -> PathBuf {
    let mut path = if cfg!(windows) {
        PathBuf::from(r"C:\")
    } else {
        PathBuf::from("/")
    };
    for segment in segments {
        path.push(segment);
    }
    path
}

#[test]
fn default_paths_are_nested_under_melo_root() {
    let root = default_melo_root();
    assert_eq!(default_config_path(), root.join("config.toml"));
    assert_eq!(default_database_path(), root.join("melo.db"));
}

#[test]
fn default_covers_dir_sits_beside_database() {
    let database = host_absolute(&["data", "melo", "melo.db"]);
    assert_eq!(
        default_covers_dir(&database),
        host_absolute(&["data", "melo", "covers"])
    );
}

#[test]
fn resolve_from_config_dir_keeps_absolute_paths() {
    let config_path = host_absolute(&["temp", "melo", "config.toml"]);
    let absolute = host_absolute(&["data", "melo.db"]);

    assert!(absolute.is_absolute());
    assert_eq!(resolve_from_config_dir(&config_path, &absolute), absolute);
}

#[test]
fn resolve_from_config_dir_anchors_relative_paths_to_config_parent() {
    let config_path = host_absolute(&["temp", "melo", "config.toml"]);
    let value = PathBuf::from("local/melo.db");

    assert_eq!(
        resolve_from_config_dir(&config_path, &value),
        config_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("local/melo.db")
    );
}
