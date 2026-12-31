use std::path::{Path, PathBuf};

use time::format_description::well_known::Rfc3339;

use crate::core::error::{MeloError, MeloResult};

const STATE_FILE_NAME: &str = "daemon.json";
const LOG_FILE_NAME: &str = "daemon.log";

/// 供本 crate 内修改 daemon 相关环境变量（`MELO_DAEMON_STATE_FILE` / `MELO_BASE_URL`）的测试共享的进程级锁，
/// 避免并发 `cargo test` 互相污染环境变量。
#[cfg(test)]
pub(crate) static TEST_ENV_LOCK: std::sync::LazyLock<tokio::sync::Mutex<()>> =
    std::sync::LazyLock::new(|| tokio::sync::Mutex::new(()));

/// daemon 运行期文件路径集合。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DaemonPaths {
    /// 注册文件路径。
    pub state_file: PathBuf,
    /// 日志文件路径。
    pub log_file: PathBuf,
}

/// 当前活跃 daemon 的注册信息。
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct DaemonRegistration {
    /// 当前 daemon 实例唯一 ID。
    pub instance_id: String,
    /// Daemon 的基础访问地址。
    pub base_url: String,
    /// Daemon 进程 ID。
    pub pid: u32,
    /// Daemon 启动时间。
    pub started_at: String,
    /// 当前 Melo 版本。
    pub version: String,
    /// 当前播放后端名。
    pub backend: String,
    /// 绑定主机。
    pub host: String,
    /// 绑定端口。
    pub port: u16,
    /// 固定日志文件路径。
    pub log_path: String,
    /// 当前 daemon 使用的数据目录（便于区分多实例与诊断）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_dir: Option<String>,
    /// 本机同用户自动鉴权凭据（仅落盘在 `0600` 权限文件中，严禁写入日志或响应）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_token: Option<String>,
}

/// 根据环境信息解析 daemon 运行期文件路径。
///
/// # 参数
/// - `explicit`：显式状态文件路径或目录路径
/// - `local_app_data`：Windows 本地应用数据目录
/// - `home_dir`：用户家目录
///
/// # 返回值
/// - `MeloResult<DaemonPaths>`：状态文件与日志文件路径
pub fn runtime_paths_from_env(
    explicit: Option<PathBuf>,
    local_app_data: Option<PathBuf>,
    home_dir: Option<PathBuf>,
) -> MeloResult<DaemonPaths> {
    let runtime_dir = if let Some(path) = explicit {
        normalize_runtime_dir(path)
    } else if let Some(root) = local_app_data {
        root.join("melo")
    } else {
        let home = home_dir
            .ok_or_else(|| MeloError::Message("daemon_state_path_unavailable".to_string()))?;
        home.join(".local").join("share").join("melo")
    };

    Ok(DaemonPaths {
        state_file: runtime_dir.join(STATE_FILE_NAME),
        log_file: runtime_dir.join(LOG_FILE_NAME),
    })
}

/// 根据当前环境变量解析 daemon 运行期文件路径。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `MeloResult<DaemonPaths>`：当前用户作用域下的运行期文件路径
pub fn runtime_paths() -> MeloResult<DaemonPaths> {
    let explicit = std::env::var_os("MELO_DAEMON_STATE_FILE")
        .map(PathBuf::from)
        .or_else(crate::core::config::paths::explicit_data_dir);
    let local_app_data = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let home_dir = std::env::var_os("HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from));
    runtime_paths_from_env(explicit, local_app_data, home_dir)
}

/// 兼容旧调用方，返回注册文件路径。
///
/// # 参数
/// - `explicit`：显式状态文件路径或目录路径
/// - `local_app_data`：Windows 本地应用数据目录
/// - `home_dir`：用户家目录
///
/// # 返回值
/// - `MeloResult<PathBuf>`：最终注册文件路径
pub fn state_file_path_from_env(
    explicit: Option<PathBuf>,
    local_app_data: Option<PathBuf>,
    home_dir: Option<PathBuf>,
) -> MeloResult<PathBuf> {
    Ok(runtime_paths_from_env(explicit, local_app_data, home_dir)?.state_file)
}

/// 兼容旧调用方，返回当前注册文件路径。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `MeloResult<PathBuf>`：当前注册文件路径
pub fn state_file_path() -> MeloResult<PathBuf> {
    Ok(runtime_paths()?.state_file)
}

/// 把 Unix 秒级时间戳格式化为 RFC3339 文本。
///
/// # 参数
/// - `seconds`：Unix 秒级时间戳
///
/// # 返回值
/// - `MeloResult<String>`：RFC3339 时间文本
pub fn started_at_text_from_unix_seconds(seconds: u64) -> MeloResult<String> {
    time::OffsetDateTime::from_unix_timestamp(seconds as i64)
        .map_err(|err| MeloError::Message(err.to_string()))?
        .format(&Rfc3339)
        .map_err(|err| MeloError::Message(err.to_string()))
}

/// 生成当前 UTC 时间的 RFC3339 文本。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `MeloResult<String>`：当前时间文本
pub fn now_started_at_text() -> MeloResult<String> {
    time::OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .map_err(|err| MeloError::Message(err.to_string()))
}

/// 从指定路径读取 daemon 注册信息。
///
/// # 参数
/// - `path`：注册文件路径
///
/// # 返回值
/// - `MeloResult<Option<DaemonRegistration>>`：存在时返回注册信息，不存在时返回 `None`
pub async fn load_registration_from(path: &Path) -> MeloResult<Option<DaemonRegistration>> {
    let json = match tokio::fs::read_to_string(path).await {
        Ok(value) => value,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(MeloError::Message(err.to_string())),
    };

    serde_json::from_str(&json)
        .map(Some)
        .map_err(|err| MeloError::Message(err.to_string()))
}

/// 读取当前 daemon 注册信息。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `MeloResult<Option<DaemonRegistration>>`：存在时返回注册信息，不存在时返回 `None`
pub async fn load_registration() -> MeloResult<Option<DaemonRegistration>> {
    let paths = runtime_paths()?;
    load_registration_from(&paths.state_file).await
}

/// 返回用户级默认运行期文件路径（忽略 `MELO_DATA_DIR`，用于跨数据目录的本机全局发现镜像）。
pub fn global_user_runtime_paths() -> MeloResult<DaemonPaths> {
    let local_app_data = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let home_dir = std::env::var_os("HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from));
    runtime_paths_from_env(None, local_app_data, home_dir)
}

/// 当未显式指定 `MELO_DAEMON_STATE_FILE`（测试隔离变量）且当前运行在自定义 `MELO_DATA_DIR` 下时，
/// 返回需要同步镜像的用户级全局 `daemon.json` 路径，确保普通终端里的 CLI 零配置自动发现现役服务。
fn mirrored_global_state_file(primary_state_file: &Path) -> Option<PathBuf> {
    if std::env::var_os("MELO_DAEMON_STATE_FILE").is_some() {
        return None;
    }
    let global = global_user_runtime_paths().ok()?.state_file;
    if global == primary_state_file {
        None
    } else {
        Some(global)
    }
}

/// 同步读取本机已注册的 daemon 凭据（仅当目标 `base_url` 与注册文件中的 `base_url` 完全一致时返回，
/// 防止将本机凭据误发往其他远端地址）。
pub fn resolve_registered_token_for_base_url(base_url: &str) -> Option<String> {
    let target = base_url.trim().trim_end_matches('/');
    if target.is_empty() {
        return None;
    }
    let mut candidates = Vec::new();
    if let Ok(paths) = runtime_paths() {
        candidates.push(paths.state_file);
    }
    if std::env::var_os("MELO_DAEMON_STATE_FILE").is_none()
        && let Ok(global) = global_user_runtime_paths()
        && !candidates.contains(&global.state_file)
    {
        candidates.push(global.state_file);
    }
    for path in candidates {
        let Ok(raw) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(reg) = serde_json::from_str::<DaemonRegistration>(&raw) else {
            continue;
        };
        if reg.base_url.trim().trim_end_matches('/') == target
            && let Some(token) = reg.api_token.map(|t| t.trim().to_string())
            && !token.is_empty()
        {
            return Some(token);
        }
    }
    None
}

/// 把注册信息以原子方式写入指定路径（Unix 强制 `0600` 权限，仅当前用户可读）。
///
/// # 参数
/// - `path`：目标注册文件路径
/// - `registration`：待持久化的注册信息
///
/// # 返回值
/// - `MeloResult<()>`：写入结果
pub async fn store_registration_to(
    path: &Path,
    registration: &DaemonRegistration,
) -> MeloResult<()> {
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
    }

    let json = serde_json::to_string_pretty(registration)
        .map_err(|err| MeloError::Message(err.to_string()))?;
    let tmp_path = path.with_extension(format!("json.tmp.{}", uuid::Uuid::new_v4()));
    write_private_file(&tmp_path, json.as_bytes()).await?;
    if let Err(err) = tokio::fs::rename(&tmp_path, path).await {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(MeloError::Message(err.to_string()));
    }
    Ok(())
}

async fn write_private_file(path: &Path, bytes: &[u8]) -> MeloResult<()> {
    use tokio::io::AsyncWriteExt;

    #[cfg(unix)]
    let mut file = {
        let mut opts = tokio::fs::OpenOptions::new();
        opts.create(true).write(true).truncate(true).mode(0o600);
        opts.open(path)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?
    };

    #[cfg(not(unix))]
    let mut file = tokio::fs::File::create(path)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

    file.write_all(bytes)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    file.flush()
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    Ok(())
}

/// 写入当前 daemon 注册信息（若运行在显式 `MELO_DATA_DIR` 下，同时原子镜像至用户级全局发现路径）。
///
/// # 参数
/// - `registration`：待持久化的注册信息
///
/// # 返回值
/// - `MeloResult<()>`：写入结果
pub async fn store_registration(registration: &DaemonRegistration) -> MeloResult<()> {
    let paths = runtime_paths()?;
    store_registration_to(&paths.state_file, registration).await?;
    if let Some(global_path) = mirrored_global_state_file(&paths.state_file)
        && let Err(err) = store_registration_to(&global_path, registration).await
    {
        tracing::warn!(
            target: "melo::daemon",
            path = %global_path.display(),
            error = %err,
            "failed to mirror daemon registration to user discovery path"
        );
    }
    Ok(())
}

/// 删除指定路径下的注册文件。
///
/// # 参数
/// - `path`：注册文件路径
///
/// # 返回值
/// - `MeloResult<()>`：删除结果，不存在时也视为成功
pub async fn clear_registration_from(path: &Path) -> MeloResult<()> {
    match tokio::fs::remove_file(path).await {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(MeloError::Message(err.to_string())),
    }
}

/// 仅当指定注册文件中的 `pid` 与 `expected_pid` 匹配时才删除，避免旧进程退出时误删新重启实例的注册记录。
pub async fn clear_registration_from_if_pid(path: &Path, expected_pid: u32) -> MeloResult<()> {
    match load_registration_from(path).await {
        Ok(Some(reg)) if reg.pid == expected_pid => clear_registration_from(path).await,
        Ok(Some(_)) | Ok(None) => Ok(()),
        Err(_) => Ok(()),
    }
}

/// 按当前进程 `pid` 匹配清理注册文件（含用户级全局镜像）。
pub async fn clear_registration_for_pid(expected_pid: u32) -> MeloResult<()> {
    let paths = runtime_paths()?;
    clear_registration_from_if_pid(&paths.state_file, expected_pid).await?;
    if let Some(global_path) = mirrored_global_state_file(&paths.state_file) {
        let _ = clear_registration_from_if_pid(&global_path, expected_pid).await;
    }
    Ok(())
}

/// 清除当前 daemon 注册信息。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `MeloResult<()>`：删除结果，不存在时也视为成功
pub async fn clear_registration() -> MeloResult<()> {
    let paths = runtime_paths()?;
    clear_registration_from(&paths.state_file).await
}

/// 规范化显式传入的运行目录。
///
/// # 参数
/// - `path`：外部传入的目录或文件路径
///
/// # 返回值
/// - `PathBuf`：可放置 `daemon.json` 与 `daemon.log` 的目录
fn normalize_runtime_dir(path: PathBuf) -> PathBuf {
    let file_name = path.file_name().and_then(|value| value.to_str());
    if matches!(file_name, Some(STATE_FILE_NAME) | Some(LOG_FILE_NAME)) {
        return path.parent().unwrap_or(Path::new(".")).to_path_buf();
    }

    if path.extension().is_some() {
        return path.parent().unwrap_or(Path::new(".")).to_path_buf();
    }

    path
}

#[cfg(test)]
mod tests;
