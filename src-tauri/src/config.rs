//! 桌面端本机壳体偏好设置（独立于 daemon 音乐库配置，保存在用户配置目录 `desktop.json`）。

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use specta::Type;

#[cfg(test)]
mod tests;

/// 桌面端壳体持久化偏好。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Type)]
#[serde(default)]
pub struct DesktopPrefs {
    /// 点击主窗口关闭按钮（`×`）时是否最小化到系统托盘继续后台播放（默认 true）。
    pub close_to_tray: bool,
}

impl Default for DesktopPrefs {
    fn default() -> Self {
        Self {
            close_to_tray: true,
        }
    }
}

/// 运行期托管的桌面端偏好与退出标志。
pub struct DesktopPrefsState {
    prefs: Mutex<DesktopPrefs>,
    path: PathBuf,
    /// 显式触发「退出 Melo」时置为 true，避免被 `CloseRequested` 最小化到托盘拦截。
    quitting: Mutex<bool>,
}

impl DesktopPrefsState {
    /// 从默认路径加载桌面端偏好（文件不存在或解析失败时优雅回退默认值）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Self`：初始化完成的偏好状态容器
    pub fn load_default() -> Self {
        let path = default_prefs_path();
        let prefs = load_from_path(&path);
        Self {
            prefs: Mutex::new(prefs),
            path,
            quitting: Mutex::new(false),
        }
    }

    /// 读取当前生效的桌面偏好快照。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `DesktopPrefs`：当前偏好副本
    pub fn snapshot(&self) -> DesktopPrefs {
        self.prefs.lock().map(|g| g.clone()).unwrap_or_default()
    }

    /// 更新 `close_to_tray` 偏好并原子落盘。
    ///
    /// # 参数
    /// - `enabled`：是否开启关闭窗口最小化到托盘
    ///
    /// # 返回值
    /// - `Result<DesktopPrefs, String>`：更新后的最新偏好快照或落盘错误
    pub fn set_close_to_tray(&self, enabled: bool) -> Result<DesktopPrefs, String> {
        let updated = {
            let mut guard = self
                .prefs
                .lock()
                .map_err(|_| "desktop prefs lock poisoned".to_string())?;
            guard.close_to_tray = enabled;
            guard.clone()
        };
        save_to_path(&self.path, &updated)?;
        Ok(updated)
    }

    /// 标记应用正在执行真正的进程退出（托盘「退出」或前端显式调用退出）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - 无
    pub fn mark_quitting(&self) {
        if let Ok(mut guard) = self.quitting.lock() {
            *guard = true;
        }
    }

    /// 返回当前是否已进入显式退出流程。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `bool`：显式退出中为 `true`
    pub fn is_quitting(&self) -> bool {
        self.quitting.lock().map(|g| *g).unwrap_or(false)
    }
}

/// 解析默认桌面端偏好配置文件路径（`<config_dir>/melo/desktop.json`）。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `PathBuf`：配置文件绝对路径
pub fn default_prefs_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("melo")
        .join("desktop.json")
}

/// 从指定路径读取桌面端偏好；文件缺失或损坏时返回默认配置。
///
/// # 参数
/// - `path`：配置文件路径
///
/// # 返回值
/// - `DesktopPrefs`：解析结果或默认偏好
pub fn load_from_path(path: &Path) -> DesktopPrefs {
    let Ok(raw) = fs::read_to_string(path) else {
        return DesktopPrefs::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

/// 将桌面端偏好以临时文件 + 重命名的方式原子写入磁盘。
///
/// # 参数
/// - `path`：目标文件路径
/// - `prefs`：待持久化偏好
///
/// # 返回值
/// - `Result<(), String>`：写入成功返回 `Ok(())`
pub fn save_to_path(path: &Path, prefs: &DesktopPrefs) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("create desktop config dir failed: {err}"))?;
    }
    let payload = serde_json::to_string_pretty(prefs)
        .map_err(|err| format!("serialize desktop prefs failed: {err}"))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, payload).map_err(|err| format!("write desktop prefs tmp failed: {err}"))?;
    fs::rename(&tmp, path).map_err(|err| format!("commit desktop prefs failed: {err}"))?;
    Ok(())
}
