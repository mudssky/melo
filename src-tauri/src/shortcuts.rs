//! 全局媒体快捷键注册（Play/Pause、Next、Previous、Stop），通过强类型事件转发至前端播控层。

use tauri::AppHandle;
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Shortcut, ShortcutState};
use tauri_specta::Event;

use crate::events::{DesktopMediaAction, DesktopMediaActionEvent};

/// 注册硬件/系统全局媒体快捷键；若快捷键已被其他软件占用或当前无图形会话，优雅降级仅记日志。
///
/// # 参数
/// - `app`：Tauri 应用句柄
///
/// # 返回值
/// - 无
pub fn register_media_shortcuts(app: &AppHandle) {
    let bindings = [
        (Code::MediaPlayPause, DesktopMediaAction::PlayPause),
        (Code::MediaTrackNext, DesktopMediaAction::Next),
        (Code::MediaTrackPrevious, DesktopMediaAction::Previous),
        (Code::MediaStop, DesktopMediaAction::Stop),
    ];

    for (code, action) in bindings {
        let shortcut = Shortcut::new(None, code);
        let result = app
            .global_shortcut()
            .on_shortcut(shortcut, move |handle, _sc, event| {
                if event.state() == ShortcutState::Pressed {
                    let _ = DesktopMediaActionEvent { action }.emit(handle);
                }
            });
        if let Err(err) = result {
            log::warn!("register global media shortcut {code:?} skipped: {err}");
        }
    }
}
