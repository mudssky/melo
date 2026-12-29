//! 系统托盘图标与菜单：支持单击唤起/隐藏主窗、快捷播控与真正退出进程。

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::config::DesktopPrefsState;
use crate::events::{DesktopMediaAction, DesktopMediaActionEvent};
use crate::window_mode::{
    DesktopWindowState, enter_mini_mode, exit_mini_mode, set_desktop_lyrics_locked,
};

const MENU_SHOW: &str = "tray_show_main";
const MENU_TOGGLE_MINI: &str = "tray_toggle_mini";
const MENU_TOGGLE_LYRICS_LOCK: &str = "tray_toggle_lyrics_lock";
const MENU_PLAY_PAUSE: &str = "tray_play_pause";
const MENU_PREV: &str = "tray_prev";
const MENU_NEXT: &str = "tray_next";
const MENU_QUIT: &str = "tray_quit";

/// 将主窗口恢复可见并置于前台聚焦。
///
/// # 参数
/// - `app`：Tauri 应用句柄
///
/// # 返回值
/// - 无
pub fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// 切换主窗口显示/隐藏状态（托盘图标左键单击触发）。
///
/// # 参数
/// - `app`：Tauri 应用句柄
///
/// # 返回值
/// - 无
pub fn toggle_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let visible = window.is_visible().unwrap_or(true);
        let minimized = window.is_minimized().unwrap_or(false);
        if visible && !minimized {
            let _ = window.hide();
        } else {
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
        }
    }
}

/// 初始化系统托盘图标与上下文菜单（无头环境或托盘服务缺失时仅记日志不崩溃）。
///
/// # 参数
/// - `app`：Tauri 应用句柄
///
/// # 返回值
/// - `Result<(), String>`：创建成功返回 `Ok(())`，失败返回可读原因
pub fn setup_system_tray(app: &AppHandle) -> Result<(), String> {
    let show_item = MenuItem::with_id(app, MENU_SHOW, "显示主窗口", true, None::<&str>)
        .map_err(|err| err.to_string())?;
    let toggle_mini_item =
        MenuItem::with_id(app, MENU_TOGGLE_MINI, "切换迷你模式", true, None::<&str>)
            .map_err(|err| err.to_string())?;
    let toggle_lyrics_lock_item = MenuItem::with_id(
        app,
        MENU_TOGGLE_LYRICS_LOCK,
        "锁定 / 解锁桌面歌词",
        true,
        None::<&str>,
    )
    .map_err(|err| err.to_string())?;
    let sep1 = PredefinedMenuItem::separator(app).map_err(|err| err.to_string())?;
    let play_pause_item =
        MenuItem::with_id(app, MENU_PLAY_PAUSE, "播放 / 暂停", true, None::<&str>)
            .map_err(|err| err.to_string())?;
    let prev_item = MenuItem::with_id(app, MENU_PREV, "上一首", true, None::<&str>)
        .map_err(|err| err.to_string())?;
    let next_item = MenuItem::with_id(app, MENU_NEXT, "下一首", true, None::<&str>)
        .map_err(|err| err.to_string())?;
    let sep2 = PredefinedMenuItem::separator(app).map_err(|err| err.to_string())?;
    let quit_item = MenuItem::with_id(app, MENU_QUIT, "退出 Melo", true, None::<&str>)
        .map_err(|err| err.to_string())?;

    let menu = Menu::with_items(
        app,
        &[
            &show_item,
            &toggle_mini_item,
            &toggle_lyrics_lock_item,
            &sep1,
            &play_pause_item,
            &prev_item,
            &next_item,
            &sep2,
            &quit_item,
        ],
    )
    .map_err(|err| err.to_string())?;

    let mut builder = TrayIconBuilder::with_id("melo-tray")
        .tooltip("Melo 音乐播放器")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            MENU_SHOW => show_main_window(app),
            MENU_TOGGLE_MINI => {
                if let (Some(prefs), Some(win_state)) = (
                    app.try_state::<DesktopPrefsState>(),
                    app.try_state::<DesktopWindowState>(),
                ) {
                    if win_state.snapshot().mini_mode {
                        let _ = exit_mini_mode(app, prefs.inner(), win_state.inner());
                    } else {
                        let _ = enter_mini_mode(app, prefs.inner(), win_state.inner());
                    }
                }
            }
            MENU_TOGGLE_LYRICS_LOCK => {
                if let Some(win_state) = app.try_state::<DesktopWindowState>() {
                    let next_locked = !win_state.snapshot().desktop_lyrics_locked;
                    let _ = set_desktop_lyrics_locked(app, win_state.inner(), next_locked);
                }
            }
            MENU_PLAY_PAUSE => {
                let _ = DesktopMediaActionEvent {
                    action: DesktopMediaAction::PlayPause,
                }
                .emit(app);
            }
            MENU_PREV => {
                let _ = DesktopMediaActionEvent {
                    action: DesktopMediaAction::Previous,
                }
                .emit(app);
            }
            MENU_NEXT => {
                let _ = DesktopMediaActionEvent {
                    action: DesktopMediaAction::Next,
                }
                .emit(app);
            }
            MENU_QUIT => {
                if let Some(prefs) = app.try_state::<DesktopPrefsState>() {
                    prefs.mark_quitting();
                }
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                toggle_main_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    builder.build(app).map_err(|err| err.to_string())?;
    Ok(())
}
