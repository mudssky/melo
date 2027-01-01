//! 系统托盘图标与菜单：支持单击唤起/隐藏主窗、WebUI 省内存模式、快捷播控、原生故障恢复与二级排障工具箱。

use std::path::PathBuf;
use std::time::Duration;

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::config::{
    ConnectionMode, DesktopPrefsState, DesktopWindowMemoryPolicy, clamp_idle_destroy_minutes,
    default_prefs_path,
};
use crate::daemon::{DaemonState, start_daemon_sidecar, stop_daemon_sidecar};
use crate::events::{DesktopMediaAction, DesktopTrayAction, DesktopTrayActionEvent};
use crate::window_mode::{
    DesktopWindowState, MAIN_WINDOW_LABEL, arm_main_window_idle_destroy, dispatch_media_action,
    ensure_main_window, enter_mini_mode, enter_webui_tray_mode, exit_mini_mode,
    open_webui_in_browser, restore_desktop_window, save_main_window_bounds,
    set_desktop_lyrics_locked, set_desktop_lyrics_open,
};

const MENU_SHOW: &str = "tray_show_main";
const MENU_OPEN_WEBUI: &str = "tray_open_webui";
const MENU_ENTER_WEBUI_MODE: &str = "tray_enter_webui_mode";
const MENU_RESTORE_DESKTOP: &str = "tray_restore_desktop_window";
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

/// 将主窗口恢复可见并置于前台聚焦；若主 WebView 已被释放销毁，则按保存几何信息动态按需重建。
///
/// # 参数
/// - `app`：Tauri 应用句柄
///
/// # 返回值
/// - 无
pub fn show_main_window(app: &AppHandle) {
    if let (Some(prefs), Some(win_state)) = (
        app.try_state::<DesktopPrefsState>(),
        app.try_state::<DesktopWindowState>(),
    ) {
        if let Err(err) = ensure_main_window(app, prefs.inner(), win_state.inner()) {
            log::warn!("ensure main window failed: {err}");
        }
        return;
    }

    if let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// 切换主窗口显示/隐藏状态（托盘图标左键单击触发）：
/// - 主窗口存在且可见：隐藏主窗口（若处于闲置自动释放策略，同步武装倒计时）；
/// - 主窗口存在但隐藏：取消闲置倒计时并恢复聚焦；
/// - 主窗口已销毁：若为纯 WebUI 托盘模式则在系统浏览器打开 WebUI，其余策略按需重建主窗口。
///
/// # 参数
/// - `app`：Tauri 应用句柄
///
/// # 返回值
/// - 无
pub fn toggle_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) {
        let visible = window.is_visible().unwrap_or(true);
        let minimized = window.is_minimized().unwrap_or(false);
        if visible && !minimized {
            if let (Some(prefs), Some(win_state)) = (
                app.try_state::<DesktopPrefsState>(),
                app.try_state::<DesktopWindowState>(),
            ) {
                save_main_window_bounds(&window, prefs.inner(), win_state.inner());
                let _ = window.hide();
                let snapshot = prefs.snapshot();
                if snapshot.window_memory_policy == DesktopWindowMemoryPolicy::IdleDestroyWebview {
                    let delay = Duration::from_secs(
                        u64::from(clamp_idle_destroy_minutes(snapshot.idle_destroy_minutes)) * 60,
                    );
                    arm_main_window_idle_destroy(app, win_state.inner(), delay);
                }
            } else {
                let _ = window.hide();
            }
        } else {
            if let Some(win_state) = app.try_state::<DesktopWindowState>() {
                win_state.cancel_idle_destroy_timer();
            }
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
        }
        return;
    }

    let policy = app
        .try_state::<DesktopPrefsState>()
        .map(|p| p.snapshot().window_memory_policy)
        .unwrap_or_default();
    if policy == DesktopWindowMemoryPolicy::WebuiTrayOnly {
        if let Err(err) = open_webui_in_browser(app) {
            log::warn!("open webui on tray click failed: {err}");
        }
    } else {
        show_main_window(app);
    }
}

/// 初始化系统托盘图标与上下文菜单（无头环境或托盘服务缺失时仅记日志不崩溃）。
///
/// 一级菜单保持精简高频（窗口与 WebUI 模式 / 播控 / 刷新界面 / 重启 / 排障与工具子菜单 / 退出）；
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
    let open_webui_item = MenuItem::with_id(
        app,
        MENU_OPEN_WEBUI,
        "在浏览器打开 WebUI",
        true,
        None::<&str>,
    )
    .map_err(|err| err.to_string())?;
    let enter_webui_mode_item = MenuItem::with_id(
        app,
        MENU_ENTER_WEBUI_MODE,
        "进入 WebUI 省内存模式",
        true,
        None::<&str>,
    )
    .map_err(|err| err.to_string())?;
    let restore_desktop_item = MenuItem::with_id(
        app,
        MENU_RESTORE_DESKTOP,
        "切换回桌面窗口模式",
        true,
        None::<&str>,
    )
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
            &open_webui_item,
            &enter_webui_mode_item,
            &restore_desktop_item,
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
            MENU_OPEN_WEBUI => {
                if let Err(err) = open_webui_in_browser(app) {
                    log::warn!("tray open webui failed: {err}");
                }
            }
            MENU_ENTER_WEBUI_MODE => {
                if let (Some(prefs), Some(daemon), Some(win_state)) = (
                    app.try_state::<DesktopPrefsState>(),
                    app.try_state::<DaemonState>(),
                    app.try_state::<DesktopWindowState>(),
                ) && let Err(err) = enter_webui_tray_mode(
                    app,
                    prefs.inner(),
                    daemon.inner(),
                    win_state.inner(),
                    true,
                ) {
                    log::warn!("tray enter webui mode failed: {err}");
                }
            }
            MENU_RESTORE_DESKTOP => {
                if let (Some(prefs), Some(win_state)) = (
                    app.try_state::<DesktopPrefsState>(),
                    app.try_state::<DesktopWindowState>(),
                ) && let Err(err) = restore_desktop_window(app, prefs.inner(), win_state.inner())
                {
                    log::warn!("tray restore desktop window failed: {err}");
                }
            }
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
            MENU_PLAY_PAUSE => dispatch_media_action(app, DesktopMediaAction::PlayPause),
            MENU_PREV => dispatch_media_action(app, DesktopMediaAction::Previous),
            MENU_NEXT => dispatch_media_action(app, DesktopMediaAction::Next),
            MENU_RELOAD => {
                show_main_window(app);
                if let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) {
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
                    if let Some(window) = bg_app.get_webview_window(MAIN_WINDOW_LABEL) {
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
                if let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) {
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
