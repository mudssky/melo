//! 暴露给前端的 `tauri-specta` 强类型 IPC 命令集合。

use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

use crate::config::{DesktopPrefs, DesktopPrefsState};
use crate::daemon::{DaemonSidecarStatus, DaemonState};
use crate::media_controls::{MediaMetadataPayload, OsMediaControlsState};

/// 返回当前本机 daemon sidecar 的 base URL（供前端本地模式直连）。
///
/// # 参数
/// - `state`：应用内托管的 daemon 状态
///
/// # 返回值
/// - `String`：形如 `http://127.0.0.1:38123` 的基础 URL
#[tauri::command]
pub fn daemon_base_url(state: State<'_, DaemonState>) -> String {
    state.base_url()
}

/// 返回本机 daemon sidecar 的完整运行状态快照（地址、端口连通性与托管归属）。
///
/// # 参数
/// - `state`：daemon 状态容器
///
/// # 返回值
/// - `DaemonSidecarStatus`：运行态快照
#[tauri::command]
pub fn daemon_status(state: State<'_, DaemonState>) -> DaemonSidecarStatus {
    state.status()
}

/// 读取当前桌面端壳体偏好设置（如关闭窗口最小化到托盘）。
///
/// # 参数
/// - `state`：偏好状态容器
///
/// # 返回值
/// - `DesktopPrefs`：当前偏好快照
#[tauri::command]
pub fn desktop_get_prefs(state: State<'_, DesktopPrefsState>) -> DesktopPrefs {
    state.snapshot()
}

/// 更新「点击关闭按钮时最小化到系统托盘」设置并原子落盘。
///
/// # 参数
/// - `enabled`：是否启用关闭最小化到托盘
/// - `state`：偏好状态容器
///
/// # 返回值
/// - `Result<DesktopPrefs, String>`：保存后的最新偏好快照
#[tauri::command]
pub fn desktop_set_close_to_tray(
    enabled: bool,
    state: State<'_, DesktopPrefsState>,
) -> Result<DesktopPrefs, String> {
    state.set_close_to_tray(enabled)
}

/// 唤起操作系统原生文件夹选择器，用于添加本机曲库根目录。
///
/// # 参数
/// - `app`：Tauri 应用句柄
///
/// # 返回值
/// - `Result<Option<String>, String>`：用户选中的绝对目录路径；取消选择返回 `Ok(None)`
#[tauri::command]
pub async fn desktop_pick_music_folder(app: AppHandle) -> Result<Option<String>, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    app.dialog()
        .file()
        .set_title("选择本地音乐曲库文件夹")
        .pick_folder(move |folder| {
            let resolved = folder
                .and_then(|fp| fp.into_path().ok())
                .map(|p| p.to_string_lossy().into_owned());
            let _ = tx.send(resolved);
        });
    tauri::async_runtime::spawn_blocking(move || {
        rx.recv()
            .map_err(|_| "folder picker dialog closed unexpectedly".to_string())
    })
    .await
    .map_err(|err| format!("folder picker join error: {err}"))?
}

/// 将当前播放曲目元数据与播放状态同步至 OS 媒体控制中心（SMTC / MPRIS / Now Playing）。
///
/// # 参数
/// - `payload`：当前曲目元信息与播放进度
/// - `state`：OS 媒体控制句柄
///
/// # 返回值
/// - `Result<(), String>`：同步成功或无可用后端时返回 `Ok(())`
#[tauri::command]
pub fn desktop_update_media_metadata(
    payload: MediaMetadataPayload,
    state: State<'_, OsMediaControlsState>,
) -> Result<(), String> {
    state.update(&payload)
}

/// 显式退出 Melo 桌面应用（绕过 `close_to_tray` 拦截并优雅停止托管 sidecar）。
///
/// # 参数
/// - `app`：Tauri 应用句柄
/// - `prefs`：偏好状态容器
///
/// # 返回值
/// - 无
#[tauri::command]
pub fn desktop_quit_app(app: AppHandle, prefs: State<'_, DesktopPrefsState>) {
    prefs.mark_quitting();
    app.exit(0);
}
