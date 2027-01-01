//! Melo v2 Tauri 桌面壳入口：复用 `apps/web` React SPA，并在 Rust 原生层托管本地 sidecar daemon、
//! `tauri-specta` 强类型 IPC、系统托盘、全局媒体快捷键、文件拖拽与 OS 媒体控制（SMTC/MPRIS/NowPlaying）。

pub mod commands;
pub mod config;
pub mod daemon;
pub mod events;
pub mod media_controls;
pub mod native_player;
pub mod offline_cache;
pub mod remote_probe;
pub mod remote_upload;
pub mod shortcuts;
pub mod tray;
pub mod updater;
pub mod window_mode;

#[cfg(test)]
mod tests;

use tauri::{DragDropEvent, Manager, RunEvent, WindowEvent};
use tauri_specta::{Builder as SpectaBuilder, Event, collect_commands, collect_events};

use crate::config::DesktopPrefsState;
use crate::daemon::{
    DaemonState, should_run_local_sidecar, start_daemon_sidecar, stop_daemon_sidecar,
};
use crate::events::{
    DesktopFilesDroppedEvent, DesktopLyricsLockEvent, DesktopLyricsStateEvent,
    DesktopLyricsSyncEvent, DesktopMediaActionEvent, DesktopPlaybackStateEvent,
    DesktopTrayActionEvent, DesktopWindowModeEvent,
};
use crate::media_controls::OsMediaControlsState;
use crate::native_player::NativePlayerState;
use crate::offline_cache::OfflineCacheManager;
use crate::window_mode::{
    CloseWindowAction, DesktopWindowState, MAIN_WINDOW_LABEL, apply_startup_window_policy,
    handle_main_window_close_requested, resolve_close_action, schedule_mini_window_moved_snap,
    should_keep_process_alive_on_zero_windows,
};

/// 构造 `tauri-specta` 强类型命令与事件注册器（运行期与 TypeScript 绑定导出共用同一真源）。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `SpectaBuilder<tauri::Wry>`：已注册全部命令与事件的构建器
pub fn build_specta_builder() -> SpectaBuilder<tauri::Wry> {
    SpectaBuilder::<tauri::Wry>::new()
        .commands(collect_commands![
            commands::daemon_base_url,
            commands::daemon_status,
            commands::desktop_get_prefs,
            commands::desktop_set_close_to_tray,
            commands::desktop_set_window_memory_policy,
            commands::desktop_open_webui_in_browser,
            commands::desktop_enter_webui_tray_mode,
            commands::desktop_restore_desktop_window,
            commands::desktop_set_browser_audio_active,
            commands::desktop_pick_music_folder,
            commands::desktop_update_media_metadata,
            commands::desktop_quit_app,
            commands::desktop_reload_window,
            commands::desktop_restart_app,
            commands::desktop_open_config_dir,
            commands::desktop_set_connection_mode,
            commands::desktop_upsert_remote_profile,
            commands::desktop_delete_remote_profile,
            commands::desktop_test_remote_connection,
            commands::desktop_upload_files_to_remote,
            commands::desktop_offline_cache_summary,
            commands::desktop_set_auto_cache_mode,
            commands::desktop_offline_list_tracks,
            commands::desktop_offline_cache_track,
            commands::desktop_offline_set_pinned,
            commands::desktop_offline_clear_auto_cache,
            commands::desktop_offline_export_track,
            commands::desktop_offline_reveal_track,
            commands::desktop_migrate_offline_cache_to_local,
            commands::desktop_offline_enqueue_play_event,
            commands::desktop_offline_flush_play_events,
            commands::desktop_check_update,
            commands::desktop_install_update,
            commands::desktop_window_state,
            commands::desktop_enter_mini_mode,
            commands::desktop_exit_mini_mode,
            commands::desktop_set_mini_playlist_expanded,
            commands::desktop_snap_mini_window,
            commands::desktop_set_mini_edge_hidden,
            commands::desktop_set_desktop_lyrics_open,
            commands::desktop_set_desktop_lyrics_locked,
            commands::desktop_sync_lyrics_overlay,
            commands::desktop_emit_media_action,
            commands::desktop_list_system_fonts,
            commands::desktop_player_play_queue,
            commands::desktop_player_update_queue,
            commands::desktop_player_toggle_play,
            commands::desktop_player_play,
            commands::desktop_player_pause,
            commands::desktop_player_stop,
            commands::desktop_player_next,
            commands::desktop_player_previous,
            commands::desktop_player_seek,
            commands::desktop_player_set_volume,
            commands::desktop_player_set_mute,
            commands::desktop_player_set_repeat,
            commands::desktop_player_set_device,
            commands::desktop_player_set_exclusive,
            commands::desktop_player_status,
            commands::desktop_player_list_devices,
            commands::desktop_subscribe_spectrum,
            commands::desktop_set_spectrum_active,
        ])
        .events(collect_events![
            DesktopMediaActionEvent,
            DesktopPlaybackStateEvent,
            DesktopFilesDroppedEvent,
            DesktopWindowModeEvent,
            DesktopLyricsSyncEvent,
            DesktopLyricsLockEvent,
            DesktopLyricsStateEvent,
            DesktopTrayActionEvent,
        ])
}

/// 启动 Tauri v2 桌面应用。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - 无（进程级运行；初始化失败时 panic）
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let specta_builder = build_specta_builder();

    let daemon_state = DaemonState::new();
    let prefs_state = DesktopPrefsState::load_default();
    let media_controls_state = OsMediaControlsState::new();
    let native_player_state = NativePlayerState::new();
    let offline_cache_state = OfflineCacheManager::new_default();
    native_player_state.attach_offline_cache(offline_cache_state.clone());
    let window_state = DesktopWindowState::new();

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(daemon_state)
        .manage(prefs_state)
        .manage(media_controls_state)
        .manage(native_player_state)
        .manage(offline_cache_state)
        .manage(window_state)
        .invoke_handler(specta_builder.invoke_handler())
        .setup(move |app| {
            specta_builder
                .mount_events(app)
                .map_err(|err| format!("mount tauri-specta events failed: {err}"))?;

            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
            }

            let handle = app.handle().clone();
            let initial_mode = handle
                .state::<DesktopPrefsState>()
                .snapshot()
                .connection_mode;
            if should_run_local_sidecar(initial_mode) {
                let bg_handle = handle.clone();
                std::thread::spawn(move || {
                    let state = bg_handle.state::<DaemonState>();
                    if let Err(err) = start_daemon_sidecar(&bg_handle, state.inner()) {
                        log::error!("failed to start melo sidecar: {err}");
                    }
                });
            } else {
                log::info!("starting in remote connection mode; skipping local melo sidecar spawn");
            }

            if let Err(err) = tray::setup_system_tray(&handle) {
                log::warn!("system tray unavailable (continuing without tray): {err}");
            }

            shortcuts::register_media_shortcuts(&handle);

            let media_state = handle.state::<OsMediaControlsState>();
            media_state.attach(&handle);

            let native_player = handle.state::<NativePlayerState>();
            native_player.attach_app(handle.clone());

            let startup_prefs = handle.state::<DesktopPrefsState>();
            let startup_win_state = handle.state::<DesktopWindowState>();
            apply_startup_window_policy(&handle, startup_prefs.inner(), startup_win_state.inner());

            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { api, .. } if window.label() == MAIN_WINDOW_LABEL => {
                let app_handle = window.app_handle();
                let prefs_state = app_handle.state::<DesktopPrefsState>();
                let win_state = app_handle.state::<DesktopWindowState>();
                let planned = resolve_close_action(
                    &prefs_state.snapshot(),
                    prefs_state.is_quitting(),
                    win_state.is_browser_audio_active(),
                );
                if planned != CloseWindowAction::AllowClose {
                    api.prevent_close();
                    if let Some(webview) = app_handle.get_webview_window(MAIN_WINDOW_LABEL) {
                        let _ = handle_main_window_close_requested(
                            app_handle,
                            &webview,
                            prefs_state.inner(),
                            win_state.inner(),
                        );
                    }
                } else {
                    win_state.cancel_idle_destroy_timer();
                }
            }
            WindowEvent::Moved(_) if window.label() == MAIN_WINDOW_LABEL => {
                let app_handle = window.app_handle();
                if let Some(win_state) = app_handle.try_state::<DesktopWindowState>() {
                    schedule_mini_window_moved_snap(app_handle, win_state.inner());
                }
            }
            WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) => {
                let normalized: Vec<String> = paths
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect();
                if !normalized.is_empty() {
                    let _ =
                        DesktopFilesDroppedEvent { paths: normalized }.emit(window.app_handle());
                }
            }
            _ => {}
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|app_handle, event| match event {
        RunEvent::ExitRequested { api, .. } => {
            if let Some(prefs_state) = app_handle.try_state::<DesktopPrefsState>()
                && should_keep_process_alive_on_zero_windows(
                    &prefs_state.snapshot(),
                    prefs_state.is_quitting(),
                )
            {
                // 销毁主 WebView 释放内存或处于纯 WebUI 托盘模式时，保持后台托盘、原生播放器与 sidecar 存活
                api.prevent_exit();
                return;
            }
            if let Some(native) = app_handle.try_state::<NativePlayerState>() {
                native.shutdown();
            }
            if let Some(state) = app_handle.try_state::<DaemonState>() {
                stop_daemon_sidecar(state.inner());
            }
        }
        RunEvent::Exit => {
            if let Some(native) = app_handle.try_state::<NativePlayerState>() {
                native.shutdown();
            }
            if let Some(state) = app_handle.try_state::<DaemonState>() {
                stop_daemon_sidecar(state.inner());
            }
        }
        _ => {}
    });
}
