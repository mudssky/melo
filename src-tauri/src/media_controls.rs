//! OS 媒体控制中心联动（Windows SMTC / Linux MPRIS / macOS MPNowPlayingInfoCenter）。
//!
//! 基于 `souvlaki` 封装；在无图形/无 D-Bus 会话环境下自动降级为空操作，绝不阻断应用启动。

use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
};
use specta::Type;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::config::DesktopPrefsState;
use crate::events::{DesktopMediaAction, DesktopMediaActionEvent};
use crate::tray::show_main_window;

/// 前端同步至 OS 媒体中心的当前曲目与播放状态。
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct MediaMetadataPayload {
    /// 曲目标题（为空时表示停止状态）。
    pub title: Option<String>,
    /// 艺人名。
    pub artist: Option<String>,
    /// 专辑名。
    pub album: Option<String>,
    /// 可选封面 URL（如 `http://127.0.0.1:38123/api/library/songs/{id}/artwork`）。
    pub cover_url: Option<String>,
    /// 当前是否正在播放。
    pub is_playing: bool,
    /// 当前播放进度（秒）。
    pub position_seconds: Option<f64>,
    /// 曲目总时长（秒）。
    pub duration_seconds: Option<f64>,
}

/// 托管在 Tauri State 中的跨平台 OS 媒体控制句柄。
pub struct OsMediaControlsState {
    controls: Mutex<Option<MediaControls>>,
}

impl Default for OsMediaControlsState {
    fn default() -> Self {
        Self::new()
    }
}

impl OsMediaControlsState {
    /// 构造尚未附着的空状态容器。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Self`：初始容器
    pub fn new() -> Self {
        Self {
            controls: Mutex::new(None),
        }
    }

    /// 尝试初始化并绑定 OS 媒体控制中心回调；平台不可用（如无头 Linux）时记录日志后静默降级。
    ///
    /// # 参数
    /// - `app`：Tauri 应用句柄
    ///
    /// # 返回值
    /// - 无
    pub fn attach(&self, app: &AppHandle) {
        #[cfg(target_os = "windows")]
        let hwnd = app
            .get_webview_window("main")
            .and_then(|win| win.hwnd().ok())
            .map(|h| h.0 as *mut std::ffi::c_void);
        #[cfg(not(target_os = "windows"))]
        let hwnd = None;

        let config = PlatformConfig {
            dbus_name: "melo_player",
            display_name: "Melo",
            hwnd,
        };

        let mut controls = match MediaControls::new(config) {
            Ok(ctrl) => ctrl,
            Err(err) => {
                log::info!("OS media controls unavailable (degraded to no-op): {err:?}");
                return;
            }
        };

        let handle = app.clone();
        if let Err(err) = controls.attach(move |event: MediaControlEvent| match event {
            MediaControlEvent::Play => {
                let _ = DesktopMediaActionEvent {
                    action: DesktopMediaAction::Play,
                }
                .emit(&handle);
            }
            MediaControlEvent::Pause => {
                let _ = DesktopMediaActionEvent {
                    action: DesktopMediaAction::Pause,
                }
                .emit(&handle);
            }
            MediaControlEvent::Toggle => {
                let _ = DesktopMediaActionEvent {
                    action: DesktopMediaAction::PlayPause,
                }
                .emit(&handle);
            }
            MediaControlEvent::Next => {
                let _ = DesktopMediaActionEvent {
                    action: DesktopMediaAction::Next,
                }
                .emit(&handle);
            }
            MediaControlEvent::Previous => {
                let _ = DesktopMediaActionEvent {
                    action: DesktopMediaAction::Previous,
                }
                .emit(&handle);
            }
            MediaControlEvent::Stop => {
                let _ = DesktopMediaActionEvent {
                    action: DesktopMediaAction::Stop,
                }
                .emit(&handle);
            }
            MediaControlEvent::Raise => show_main_window(&handle),
            MediaControlEvent::Quit => {
                if let Some(prefs) = handle.try_state::<DesktopPrefsState>() {
                    prefs.mark_quitting();
                }
                handle.exit(0);
            }
            _ => {}
        }) {
            log::warn!("attach OS media controls callback failed: {err:?}");
            return;
        }

        if let Ok(mut guard) = self.controls.lock() {
            *guard = Some(controls);
        }
    }

    /// 同步最新曲目元数据与播放进度到系统媒体中心。
    ///
    /// # 参数
    /// - `payload`：曲目元信息与播放状态
    ///
    /// # 返回值
    /// - `Result<(), String>`：更新成功或无可用后端时返回 `Ok(())`
    pub fn update(&self, payload: &MediaMetadataPayload) -> Result<(), String> {
        let mut guard = self
            .controls
            .lock()
            .map_err(|_| "media controls lock poisoned".to_string())?;
        let Some(controls) = guard.as_mut() else {
            return Ok(());
        };

        let duration = payload
            .duration_seconds
            .filter(|v| v.is_finite() && *v > 0.0)
            .map(Duration::from_secs_f64);

        let metadata = MediaMetadata {
            title: payload.title.as_deref(),
            artist: payload.artist.as_deref(),
            album: payload.album.as_deref(),
            cover_url: payload.cover_url.as_deref(),
            duration,
        };
        let _ = controls.set_metadata(metadata);

        let progress = payload
            .position_seconds
            .filter(|v| v.is_finite() && *v >= 0.0)
            .map(|secs| MediaPosition(Duration::from_secs_f64(secs)));

        let playback = if payload.title.is_none() {
            MediaPlayback::Stopped
        } else if payload.is_playing {
            MediaPlayback::Playing { progress }
        } else {
            MediaPlayback::Paused { progress }
        };
        let _ = controls.set_playback(playback);
        Ok(())
    }
}
