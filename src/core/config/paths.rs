use std::env;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// 配置文件路径的解析来源标识（供 `/api/system/config`、Web 设置页与 CLI 透明展示）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ConfigLocationSource {
    /// 来自环境变量 `MELO_CONFIG_PATH`。
    EnvConfigPath,
    /// 来自兼容环境变量 `MELO_CONFIG`。
    EnvConfig,
    /// 来自统一应用数据目录 `MELO_DATA_DIR/config.toml`（自托管 / systemd / Docker 推荐）。
    EnvDataDir,
    /// 回落至平台标准用户配置目录（如 `~/.config/melo/config.toml`）。
    #[default]
    UserConfigDir,
    /// 由调用方通过 `Settings::load_from_path(...)` 显式传入。
    ExplicitPath,
}

impl ConfigLocationSource {
    /// 返回稳定字符串标识。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `&'static str`：稳定 snake_case 来源名
    pub fn as_str(self) -> &'static str {
        match self {
            Self::EnvConfigPath => "env_config_path",
            Self::EnvConfig => "env_config",
            Self::EnvDataDir => "env_data_dir",
            Self::UserConfigDir => "user_config_dir",
            Self::ExplicitPath => "explicit_path",
        }
    }
}

/// 配置文件路径解析结果（附带来源标识与磁盘存在状态）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedConfigLocation {
    /// 最终选中的配置文件路径。
    pub path: PathBuf,
    /// 该路径命中的优先级来源。
    pub source: ConfigLocationSource,
    /// 加载时刻该配置文件是否真实存在于磁盘。
    pub exists: bool,
}

/// 统一按优先级解析当前进程应加载的配置文件路径与来源：
/// 1. `MELO_CONFIG_PATH`；
/// 2. `MELO_CONFIG`（兼容旧环境变量）；
/// 3. `MELO_DATA_DIR/config.toml`（自托管 / systemd 单一数据目录）；
/// 4. 平台标准配置目录 `<config_dir>/melo/config.toml`。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `ResolvedConfigLocation`：解析后的配置路径、来源与文件存在状态
pub fn resolve_config_location() -> ResolvedConfigLocation {
    if let Ok(raw) = env::var("MELO_CONFIG_PATH") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            let path = PathBuf::from(trimmed);
            let exists = path.is_file();
            return ResolvedConfigLocation {
                path,
                source: ConfigLocationSource::EnvConfigPath,
                exists,
            };
        }
    }
    if let Ok(raw) = env::var("MELO_CONFIG") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            let path = PathBuf::from(trimmed);
            let exists = path.is_file();
            return ResolvedConfigLocation {
                path,
                source: ConfigLocationSource::EnvConfig,
                exists,
            };
        }
    }
    if let Some(data_dir) = explicit_data_dir() {
        let path = data_dir.join("config.toml");
        let exists = path.is_file();
        return ResolvedConfigLocation {
            path,
            source: ConfigLocationSource::EnvDataDir,
            exists,
        };
    }
    let path = default_config_path();
    let exists = path.is_file();
    ResolvedConfigLocation {
        path,
        source: ConfigLocationSource::UserConfigDir,
        exists,
    }
}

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
