//! 系统托盘图标与菜单：支持单击唤起/隐藏主窗、快捷播控、原生故障恢复与二级排障工具箱。

use std::path::PathBuf;

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::config::{ConnectionMode, DesktopPrefsState, default_prefs_path};
use crate::daemon::{DaemonState, start_daemon_sidecar, stop_daemon_sidecar};
use crate::events::{
    DesktopMediaAction, DesktopMediaActionEvent, DesktopTrayAction, DesktopTrayActionEvent,
};
use crate::window_mode::{
    DesktopWindowState, enter_mini_mode, exit_mini_mode, set_desktop_lyrics_locked,
    set_desktop_lyrics_open,
};

const MENU_SHOW: &str = "tray_show_main";
const MENU_TOGGLE_MINI: &str = "tray_toggle_mini";
const MENU_TOGGLE_LYRICS: &str = "tray_toggle_lyrics";
const MENU_TOGGLE_LYRICS_LOCK: &str = "tray_toggle_lyrics_lock";
const MENU_PLAY_PAUSE: &str = "tray_play_pause";
const MENU_PREV: &str = "tray_prev";
const MENU_NEXT: &str = "tray_next";
const MENU_RELOAD: &str = "tray_reload_window";
const MENU_RESTART: &str = "tray_restart_app";
const MENU_SWITCH_LOCAL: &str = "tray_switch_local";
const MENU_OPEN_SETTINGS: &str = "tray_open_settings";
const MENU_OPEN_CONFIG_DIR: &str = "tray_open_config_dir";
const MENU_CHECK_UPDATE: &str = "tray_check_update";
const MENU_TOGGLE_DEVTOOLS: &str = "tray_toggle_devtools";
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
/// 一级菜单保持精简高频（窗口 / 播控 / 刷新界面 / 重启 / 排障与工具子菜单 / 退出）；
/// 低频排障入口统一收进「排障与工具」二级子菜单。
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
    let toggle_lyrics_item = MenuItem::with_id(
        app,
        MENU_TOGGLE_LYRICS,
        "显示 / 隐藏桌面歌词",
        true,
        None::<&str>,
    )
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
    let reload_item = MenuItem::with_id(app, MENU_RELOAD, "刷新界面", true, None::<&str>)
        .map_err(|err| err.to_string())?;
    let restart_item = MenuItem::with_id(app, MENU_RESTART, "重启 Melo", true, None::<&str>)
        .map_err(|err| err.to_string())?;

    // 二级子菜单：排障与工具（低频实用能力收拢于此，保持一级菜单精简）
    let switch_local_item = MenuItem::with_id(
        app,
        MENU_SWITCH_LOCAL,
        "切回本机独立模式",
        true,
        None::<&str>,
    )
    .map_err(|err| err.to_string())?;
    let open_settings_item = MenuItem::with_id(
        app,
        MENU_OPEN_SETTINGS,
        "打开设置与连接诊断",
        true,
        None::<&str>,
    )
    .map_err(|err| err.to_string())?;
    let tools_sep = PredefinedMenuItem::separator(app).map_err(|err| err.to_string())?;
    let open_config_dir_item = MenuItem::with_id(
        app,
        MENU_OPEN_CONFIG_DIR,
        "打开配置目录",
        true,
        None::<&str>,
    )
    .map_err(|err| err.to_string())?;
    let check_update_item =
        MenuItem::with_id(app, MENU_CHECK_UPDATE, "检查更新", true, None::<&str>)
            .map_err(|err| err.to_string())?;
    let devtools_item = MenuItem::with_id(
        app,
        MENU_TOGGLE_DEVTOOLS,
        "打开 / 关闭开发者工具",
        true,
        None::<&str>,
    )
    .map_err(|err| err.to_string())?;

    let tools_submenu = Submenu::with_items(
        app,
        "排障与工具",
        true,
        &[
            &switch_local_item,
            &open_settings_item,
            &tools_sep,
            &open_config_dir_item,
            &check_update_item,
            &devtools_item,
        ],
    )
    .map_err(|err| err.to_string())?;

    let sep3 = PredefinedMenuItem::separator(app).map_err(|err| err.to_string())?;
    let quit_item = MenuItem::with_id(app, MENU_QUIT, "退出 Melo", true, None::<&str>)
        .map_err(|err| err.to_string())?;

    let menu = Menu::with_items(
        app,
        &[
            &show_item,
            &toggle_mini_item,
            &toggle_lyrics_item,
            &toggle_lyrics_lock_item,
            &sep1,
            &play_pause_item,
            &prev_item,
            &next_item,
            &sep2,
            &reload_item,
            &restart_item,
            &tools_submenu,
            &sep3,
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
            MENU_TOGGLE_LYRICS => {
                if let (Some(prefs), Some(win_state)) = (
                    app.try_state::<DesktopPrefsState>(),
                    app.try_state::<DesktopWindowState>(),
                ) {
                    let next_open = !win_state.snapshot().desktop_lyrics_open;
                    let _ =
                        set_desktop_lyrics_open(app, prefs.inner(), win_state.inner(), next_open);
                }
            }
            MENU_TOGGLE_LYRICS_LOCK => {
                if let Some(win_state) = app.try_state::<DesktopWindowState>() {
                    let snap = win_state.snapshot();
                    if snap.desktop_lyrics_open {
                        let _ = set_desktop_lyrics_locked(
                            app,
                            win_state.inner(),
                            !snap.desktop_lyrics_locked,
                        );
                    }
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
            MENU_RELOAD => {
                show_main_window(app);
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.reload();
                }
            }
            MENU_RESTART => {
                if let Some(prefs) = app.try_state::<DesktopPrefsState>() {
                    prefs.mark_quitting();
                }
                if let Some(daemon) = app.try_state::<DaemonState>() {
                    stop_daemon_sidecar(daemon.inner());
                }
                app.restart();
            }
            MENU_SWITCH_LOCAL => {
                if let Some(prefs) = app.try_state::<DesktopPrefsState>() {
                    let _ = prefs.set_connection_mode(ConnectionMode::Local, None);
                }
                let bg_app = app.clone();
                std::thread::spawn(move || {
                    if let Some(daemon) = bg_app.try_state::<DaemonState>()
                        && let Err(err) = start_daemon_sidecar(&bg_app, daemon.inner())
                    {
                        log::warn!("failed to start local sidecar on tray switch: {err}");
                    }
                    show_main_window(&bg_app);
                    if let Some(window) = bg_app.get_webview_window("main") {
                        let _ = window.eval(
                            "try{localStorage.removeItem('melo.v2.baseUrl');localStorage.removeItem('melo.v2.apiToken');}catch(e){}",
                        );
                        let _ = window.reload();
                    }
                });
            }
            MENU_OPEN_SETTINGS => {
                show_main_window(app);
                let _ = DesktopTrayActionEvent {
                    action: DesktopTrayAction::OpenSettings,
                }
                .emit(app);
            }
            MENU_OPEN_CONFIG_DIR => {
                let prefs_file = default_prefs_path();
                let dir = prefs_file
                    .parent()
                    .map(std::path::Path::to_path_buf)
                    .unwrap_or_else(|| PathBuf::from("."));
                let _ = std::fs::create_dir_all(&dir);
                if let Err(err) = open::that(&dir) {
                    log::warn!("failed to open desktop config dir {}: {err}", dir.display());
                }
            }
            MENU_CHECK_UPDATE => {
                show_main_window(app);
                let _ = DesktopTrayActionEvent {
                    action: DesktopTrayAction::CheckUpdate,
                }
                .emit(app);
            }
            MENU_TOGGLE_DEVTOOLS => {
                show_main_window(app);
                if let Some(window) = app.get_webview_window("main") {
                    if window.is_devtools_open() {
                        window.close_devtools();
                    } else {
                        window.open_devtools();
                    }
                }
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
