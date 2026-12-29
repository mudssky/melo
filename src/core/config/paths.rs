use std::env;
use std::path::{Path, PathBuf};

/// 返回平台默认 Melo 根目录。
///
/// 优先尊重统一应用数据目录 `MELO_DATA_DIR`（自托管 / systemd 推荐单一数据目录），
/// 未设置时回退到平台标准配置目录 `<config_dir>/melo`。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `PathBuf`：平台标准 Melo 根目录
pub fn default_melo_root() -> PathBuf {
    if let Some(data_dir) = explicit_data_dir() {
        return data_dir;
    }
    dirs::config_dir()
        .unwrap_or_else(|| env::current_dir().expect("current dir unavailable"))
        .join("melo")
}

/// 读取显式设置的统一应用数据目录 `MELO_DATA_DIR`。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `Option<PathBuf>`：当环境变量存在且非空时返回对应目录路径
pub fn explicit_data_dir() -> Option<PathBuf> {
    env::var("MELO_DATA_DIR")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// 返回默认配置文件路径。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `PathBuf`：默认配置文件路径
pub fn default_config_path() -> PathBuf {
    default_melo_root().join("config.toml")
}

/// 返回默认数据库文件路径。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `PathBuf`：默认数据库路径
pub fn default_database_path() -> PathBuf {
    default_melo_root().join("melo.db")
}

/// 根据数据库路径推导封面缓存目录：`<data>/covers`。
///
/// # 参数
/// - `database_path`：SQLite 数据库文件路径
///
/// # 返回值
/// - `PathBuf`：封面缓存目录
pub fn default_covers_dir(database_path: &Path) -> PathBuf {
    database_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("covers")
}

/// 根据数据库路径推导统一非音轨真源 Blob 存储目录：`<data>/blobs`。
///
/// # 参数
/// - `database_path`：SQLite 数据库文件路径
///
/// # 返回值
/// - `PathBuf`：Blob 存储根目录
pub fn default_blobs_dir(database_path: &Path) -> PathBuf {
    database_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("blobs")
}

/// 基于配置文件目录解析相对路径。
///
/// # 参数
/// - `config_path`：配置文件绝对路径
/// - `value`：配置中的路径值
///
/// # 返回值
/// - `PathBuf`：解析后的绝对路径
pub fn resolve_from_config_dir(config_path: &Path, value: &Path) -> PathBuf {
    if value.is_absolute() {
        return value.to_path_buf();
    }

    config_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(value)
}

#[cfg(test)]
mod tests;
