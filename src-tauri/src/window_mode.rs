//! 桌面端单 WebView 迷你胶囊形态变换、多屏安全磁吸定位与按需透明穿透桌面歌词窗口管理。

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{
    AppHandle, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent,
};
use tauri_specta::Event;

use crate::config::{DesktopPrefsState, WindowBounds, WindowPosition};
use crate::events::{DesktopLyricsLockEvent, DesktopLyricsStateEvent, DesktopWindowModeEvent};

#[cfg(test)]
mod tests;

/// 主窗口标签。
pub const MAIN_WINDOW_LABEL: &str = "main";
/// 独立透明桌面悬浮歌词窗口标签（按需创建、关闭即销毁）。
pub const DESKTOP_LYRICS_WINDOW_LABEL: &str = "desktop-lyrics";

/// 迷你胶囊默认宽度（逻辑像素）。
pub const MINI_WIDTH: u32 = 340;
/// 迷你胶囊默认高度（逻辑像素）。
pub const MINI_HEIGHT: u32 = 68;
/// 迷你胶囊原地向下展开播放列表时的总高度（逻辑像素）。
pub const MINI_EXPANDED_HEIGHT: u32 = 360;
/// 主窗口最小尺寸与默认恢复尺寸。
pub const MAIN_MIN_WIDTH: u32 = 390;
pub const MAIN_MIN_HEIGHT: u32 = 600;
pub const MAIN_DEFAULT_WIDTH: u32 = 1200;
pub const MAIN_DEFAULT_HEIGHT: u32 = 800;
/// 独立桌面歌词窗口默认与合法尺寸边界（逻辑像素）。
pub const LYRICS_MIN_WIDTH: u32 = 360;
pub const LYRICS_MIN_HEIGHT: u32 = 84;
pub const LYRICS_MAX_WIDTH: u32 = 1400;
pub const LYRICS_MAX_HEIGHT: u32 = 360;
pub const LYRICS_DEFAULT_WIDTH: u32 = 560;
pub const LYRICS_DEFAULT_HEIGHT: u32 = 112;
/// 首次开启桌面歌词窗时距离主屏底边的默认留白（避让任务栏 / Dock）。
pub const LYRICS_DEFAULT_BOTTOM_MARGIN: i32 = 88;
/// 拖拽或缩放桌面歌词窗时的磁盘持久化节流间隔，避免频繁写盘。
const LYRICS_BOUNDS_SAVE_INTERVAL: Duration = Duration::from_millis(300);
/// 靠近屏幕边缘自动磁吸对齐的距离阈值（像素）。
pub const EDGE_SNAP_THRESHOLD: i32 = 18;

/// 矩形显示器可视工作区描述（供纯函数多屏越界保护与磁吸单元测试）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// 暴露给前端的桌面窗口模式与桌面歌词状态快照。
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, Type)]
pub struct DesktopWindowStateSnapshot {
    /// 主窗口当前是否处于迷你胶囊形态。
    pub mini_mode: bool,
    /// 迷你模式下是否展开了原地播放列表。
    pub mini_playlist_expanded: bool,
    /// 独立桌面悬浮歌词窗口是否已创建打开。
    pub desktop_lyrics_open: bool,
    /// 独立桌面悬浮歌词是否处于鼠标穿透锁定态。
    pub desktop_lyrics_locked: bool,
}

/// 托管在 Tauri State 中的桌面窗口模式状态。
pub struct DesktopWindowState {
    inner: Mutex<DesktopWindowStateSnapshot>,
}

impl Default for DesktopWindowState {
    fn default() -> Self {
        Self::new()
    }
}

impl DesktopWindowState {
    /// 构造默认主窗口运行状态。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Self`：初始状态容器
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(DesktopWindowStateSnapshot::default()),
        }
    }

    /// 读取当前窗口状态快照。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `DesktopWindowStateSnapshot`：状态快照
    pub fn snapshot(&self) -> DesktopWindowStateSnapshot {
        self.inner.lock().map(|g| *g).unwrap_or_default()
    }

    fn update<F>(&self, f: F) -> DesktopWindowStateSnapshot
    where
        F: FnOnce(&mut DesktopWindowStateSnapshot),
    {
        if let Ok(mut guard) = self.inner.lock() {
            f(&mut guard);
            *guard
        } else {
            DesktopWindowStateSnapshot::default()
        }
    }
}

/// 校验目标窗口坐标是否仍在任一已连接显示器的可视范围内；
/// 若多屏拓扑变化导致越界，自动回退至主屏安全可视区域。
///
/// # 参数
/// - `desired`：期望恢复的窗口左上角坐标
/// - `win_width`：窗口宽度
/// - `win_height`：窗口高度
/// - `monitors`：当前已连接显示器列表（第 0 个视为主屏）
///
/// # 返回值
/// - `WindowPosition`：保证可见的安全窗口坐标
pub fn clamp_position_to_monitors(
    desired: WindowPosition,
    win_width: u32,
    win_height: u32,
    monitors: &[MonitorRect],
) -> WindowPosition {
    let Some(primary) = monitors.first().copied() else {
        return WindowPosition {
            x: desired.x.max(0),
            y: desired.y.max(0),
        };
    };

    let w = win_width as i32;
    let h = win_height as i32;

    // 若窗口至少有一半落在某块已连接显示器内，则保留在该显示器并夹紧到其边界内
    for mon in monitors {
        let center_x = desired.x + w / 2;
        let center_y = desired.y + h / 2;
        let in_x = center_x >= mon.x && center_x <= mon.x + mon.width as i32;
        let in_y = center_y >= mon.y && center_y <= mon.y + mon.height as i32;
        if in_x && in_y {
            return clamp_inside_rect(desired, win_width, win_height, *mon);
        }
    }

    // 多屏断开或坐标越界：回退主屏右下角安全可视区（留 24px 边距）
    let fallback = WindowPosition {
        x: primary.x + (primary.width as i32 - w - 24).max(16),
        y: primary.y + (primary.height as i32 - h - 64).max(16),
    };
    clamp_inside_rect(fallback, win_width, win_height, primary)
}

/// 当窗口靠近显示器四边（距离 `<= threshold`）时自动磁吸贴边对齐。
///
/// # 参数
/// - `pos`：当前窗口坐标
/// - `win_width`：窗口宽度
/// - `win_height`：窗口高度
/// - `monitor`：所在显示器矩形
/// - `threshold`：磁吸触发像素距离
///
/// # 返回值
/// - `WindowPosition`：磁吸修正后的窗口坐标
pub fn snap_position_to_edges(
    pos: WindowPosition,
    win_width: u32,
    win_height: u32,
    monitor: MonitorRect,
    threshold: i32,
) -> WindowPosition {
    let clamped = clamp_inside_rect(pos, win_width, win_height, monitor);
    let max_x = monitor.x + (monitor.width as i32 - win_width as i32).max(0);
    let max_y = monitor.y + (monitor.height as i32 - win_height as i32).max(0);

    let x = if (clamped.x - monitor.x).abs() <= threshold {
        monitor.x
    } else if (max_x - clamped.x).abs() <= threshold {
        max_x
    } else {
        clamped.x
    };

    let y = if (clamped.y - monitor.y).abs() <= threshold {
        monitor.y
    } else if (max_y - clamped.y).abs() <= threshold {
        max_y
    } else {
        clamped.y
    };

    WindowPosition { x, y }
}

fn clamp_inside_rect(
    pos: WindowPosition,
    win_width: u32,
    win_height: u32,
    rect: MonitorRect,
) -> WindowPosition {
    let max_x = rect.x + (rect.width as i32 - win_width as i32).max(0);
    let max_y = rect.y + (rect.height as i32 - win_height as i32).max(0);
    WindowPosition {
        x: pos.x.clamp(rect.x, max_x),
        y: pos.y.clamp(rect.y, max_y),
    }
}

fn collect_monitor_rects(app: &AppHandle) -> Vec<MonitorRect> {
    let Ok(monitors) = app.available_monitors() else {
        return Vec::new();
    };
    monitors
        .into_iter()
        .map(|m| {
            let pos = m.position();
            let size = m.size();
            MonitorRect {
                x: pos.x,
                y: pos.y,
                width: size.width,
                height: size.height,
            }
        })
        .collect()
}

/// 将主窗口单 WebView 原地变形为 `340×68` 无边框置顶迷你胶囊。
///
/// # 参数
/// - `app`：Tauri 应用句柄
/// - `prefs`：偏好状态容器（用于保存主窗尺寸与恢复迷你坐标）
/// - `state`：窗口模式状态容器
///
/// # 返回值
/// - `Result<DesktopWindowStateSnapshot, String>`：切换后的最新窗口状态
pub fn enter_mini_mode(
    app: &AppHandle,
    prefs: &DesktopPrefsState,
    state: &DesktopWindowState,
) -> Result<DesktopWindowStateSnapshot, String> {
    let window = app
        .get_webview_window(MAIN_WINDOW_LABEL)
        .ok_or_else(|| "main window not found".to_string())?;

    // 离开主窗前记住完整尺寸与位置
    if !state.snapshot().mini_mode
        && let (Ok(pos), Ok(size)) = (window.outer_position(), window.inner_size())
    {
        let _ = prefs.save_main_bounds(WindowBounds {
            x: pos.x,
            y: pos.y,
            width: size.width.max(MAIN_MIN_WIDTH),
            height: size.height.max(MAIN_MIN_HEIGHT),
        });
    }

    let _ = window.unmaximize();
    let _ = window.set_decorations(false);
    let _ = window.set_always_on_top(true);
    let _ = window.set_resizable(false);
    let _ = window.set_min_size(Some(LogicalSize::new(
        f64::from(MINI_WIDTH),
        f64::from(MINI_HEIGHT),
    )));
    let _ = window.set_size(LogicalSize::new(
        f64::from(MINI_WIDTH),
        f64::from(MINI_HEIGHT),
    ));

    let monitors = collect_monitor_rects(app);
    let desired = prefs
        .snapshot()
        .mini_position
        .unwrap_or(WindowPosition { x: 40, y: 40 });
    let safe_pos = clamp_position_to_monitors(desired, MINI_WIDTH, MINI_HEIGHT, &monitors);
    let _ = window.set_position(PhysicalPosition::new(safe_pos.x, safe_pos.y));
    let _ = window.show();
    let _ = window.set_focus();

    let next = state.update(|s| {
        s.mini_mode = true;
        s.mini_playlist_expanded = false;
    });
    let _ = DesktopWindowModeEvent {
        mini_mode: true,
        playlist_expanded: false,
    }
    .emit(app);
    Ok(next)
}

/// 从迷你胶囊一键还原完整主窗口（恢复装饰栏、取消置顶并回放主窗尺寸与坐标）。
///
/// # 参数
/// - `app`：Tauri 应用句柄
/// - `prefs`：偏好状态容器
/// - `state`：窗口模式状态容器
///
/// # 返回值
/// - `Result<DesktopWindowStateSnapshot, String>`：还原后的最新窗口状态
pub fn exit_mini_mode(
    app: &AppHandle,
    prefs: &DesktopPrefsState,
    state: &DesktopWindowState,
) -> Result<DesktopWindowStateSnapshot, String> {
    let window = app
        .get_webview_window(MAIN_WINDOW_LABEL)
        .ok_or_else(|| "main window not found".to_string())?;

    if state.snapshot().mini_mode
        && let Ok(pos) = window.outer_position()
    {
        let _ = prefs.save_mini_position(WindowPosition { x: pos.x, y: pos.y });
    }

    let bounds = prefs.snapshot().main_bounds.unwrap_or(WindowBounds {
        x: 120,
        y: 80,
        width: MAIN_DEFAULT_WIDTH,
        height: MAIN_DEFAULT_HEIGHT,
    });

    let _ = window.set_always_on_top(false);
    let _ = window.set_decorations(true);
    let _ = window.set_resizable(true);
    let _ = window.set_min_size(Some(LogicalSize::new(
        f64::from(MAIN_MIN_WIDTH),
        f64::from(MAIN_MIN_HEIGHT),
    )));
    let _ = window.set_size(LogicalSize::new(
        f64::from(bounds.width.max(MAIN_MIN_WIDTH)),
        f64::from(bounds.height.max(MAIN_MIN_HEIGHT)),
    ));

    let monitors = collect_monitor_rects(app);
    let safe_pos = clamp_position_to_monitors(
        WindowPosition {
            x: bounds.x,
            y: bounds.y,
        },
        bounds.width,
        bounds.height,
        &monitors,
    );
    let _ = window.set_position(PhysicalPosition::new(safe_pos.x, safe_pos.y));
    let _ = window.show();
    let _ = window.set_focus();

    let next = state.update(|s| {
        s.mini_mode = false;
        s.mini_playlist_expanded = false;
    });
    let _ = DesktopWindowModeEvent {
        mini_mode: false,
        playlist_expanded: false,
    }
    .emit(app);
    Ok(next)
}

/// 在迷你模式下原地纵向撑高（`340×360`）或收起（`340×68`）播放列表面板。
///
/// # 参数
/// - `app`：Tauri 应用句柄
/// - `state`：窗口模式状态容器
/// - `expanded`：是否展开播放列表
///
/// # 返回值
/// - `Result<DesktopWindowStateSnapshot, String>`：最新窗口状态
pub fn set_mini_playlist_expanded(
    app: &AppHandle,
    state: &DesktopWindowState,
    expanded: bool,
) -> Result<DesktopWindowStateSnapshot, String> {
    let current = state.snapshot();
    if !current.mini_mode {
        return Ok(current);
    }
    let window = app
        .get_webview_window(MAIN_WINDOW_LABEL)
        .ok_or_else(|| "main window not found".to_string())?;
    let target_h = if expanded {
        MINI_EXPANDED_HEIGHT
    } else {
        MINI_HEIGHT
    };
    let _ = window.set_size(LogicalSize::new(f64::from(MINI_WIDTH), f64::from(target_h)));
    let next = state.update(|s| {
        s.mini_playlist_expanded = expanded;
    });
    let _ = DesktopWindowModeEvent {
        mini_mode: true,
        playlist_expanded: expanded,
    }
    .emit(app);
    Ok(next)
}

/// 拖拽结束时对迷你胶囊执行屏幕边缘磁吸对齐并持久化坐标。
///
/// # 参数
/// - `app`：Tauri 应用句柄
/// - `prefs`：偏好状态容器
/// - `state`：窗口模式状态容器
///
/// # 返回值
/// - `Result<WindowPosition, String>`：磁吸后的最终坐标
pub fn snap_mini_window(
    app: &AppHandle,
    prefs: &DesktopPrefsState,
    state: &DesktopWindowState,
) -> Result<WindowPosition, String> {
    let window = app
        .get_webview_window(MAIN_WINDOW_LABEL)
        .ok_or_else(|| "main window not found".to_string())?;
    let pos = window
        .outer_position()
        .map_err(|err| format!("read mini window position failed: {err}"))?;
    let size = window
        .outer_size()
        .map_err(|err| format!("read mini window size failed: {err}"))?;

    let raw = WindowPosition { x: pos.x, y: pos.y };
    let snapped = if let Ok(Some(mon)) = window.current_monitor() {
        let rect = MonitorRect {
            x: mon.position().x,
            y: mon.position().y,
            width: mon.size().width,
            height: mon.size().height,
        };
        snap_position_to_edges(raw, size.width, size.height, rect, EDGE_SNAP_THRESHOLD)
    } else {
        raw
    };

    if snapped != raw {
        let _ = window.set_position(PhysicalPosition::new(snapped.x, snapped.y));
    }
    if state.snapshot().mini_mode {
        let _ = prefs.save_mini_position(snapped);
    }
    Ok(snapped)
}

/// 将桌面歌词窗口尺寸钳制在合理可读边界内（最小 `360×84`，最大 `1400×360`）。
///
/// # 参数
/// - `width`：期望宽度（逻辑像素）
/// - `height`：期望高度（逻辑像素）
///
/// # 返回值
/// - `(u32, u32)`：合法范围的 `(width, height)`
pub fn clamp_lyrics_size(width: u32, height: u32) -> (u32, u32) {
    (
        width.clamp(LYRICS_MIN_WIDTH, LYRICS_MAX_WIDTH),
        height.clamp(LYRICS_MIN_HEIGHT, LYRICS_MAX_HEIGHT),
    )
}

/// 计算首次开启桌面歌词窗口时的默认落位：主显示器水平居中、底边上方留出任务栏/Dock 边距。
///
/// # 参数
/// - `monitors`：当前已连接显示器列表（第 0 个视为主屏）
///
/// # 返回值
/// - `WindowBounds`：默认几何尺寸与屏幕坐标
pub fn default_lyrics_bounds(monitors: &[MonitorRect]) -> WindowBounds {
    let width = LYRICS_DEFAULT_WIDTH;
    let height = LYRICS_DEFAULT_HEIGHT;
    let Some(primary) = monitors.first().copied() else {
        return WindowBounds {
            x: 240,
            y: 760,
            width,
            height,
        };
    };

    let desired = WindowPosition {
        x: primary.x + ((primary.width as i32 - width as i32) / 2).max(0),
        y: primary.y
            + (primary.height as i32 - height as i32 - LYRICS_DEFAULT_BOTTOM_MARGIN).max(16),
    };
    let clamped = clamp_inside_rect(desired, width, height, primary);
    WindowBounds {
        x: clamped.x,
        y: clamped.y,
        width,
        height,
    }
}

/// 解析打开桌面歌词窗口时应使用的安全几何范围：
/// - 优先恢复持久化 `lyrics_bounds`（夹紧尺寸与多屏坐标）；
/// - 次选兼容旧版 `lyrics_position` + 默认尺寸；
/// - 均缺失时回退主屏底部居中默认落位。
///
/// # 参数
/// - `saved_bounds`：持久化的完整尺寸与坐标
/// - `saved_position`：旧版仅保存坐标的回退值
/// - `monitors`：当前已连接显示器列表
///
/// # 返回值
/// - `WindowBounds`：可直接应用于窗口构建与定位的安全几何范围
pub fn resolve_lyrics_window_bounds(
    saved_bounds: Option<WindowBounds>,
    saved_position: Option<WindowPosition>,
    monitors: &[MonitorRect],
) -> WindowBounds {
    if let Some(bounds) = saved_bounds {
        let (width, height) = clamp_lyrics_size(bounds.width, bounds.height);
        let safe_pos = clamp_position_to_monitors(
            WindowPosition {
                x: bounds.x,
                y: bounds.y,
            },
            width,
            height,
            monitors,
        );
        return WindowBounds {
            x: safe_pos.x,
            y: safe_pos.y,
            width,
            height,
        };
    }

    if let Some(pos) = saved_position {
        let (width, height) = (LYRICS_DEFAULT_WIDTH, LYRICS_DEFAULT_HEIGHT);
        let safe_pos = clamp_position_to_monitors(pos, width, height, monitors);
        return WindowBounds {
            x: safe_pos.x,
            y: safe_pos.y,
            width,
            height,
        };
    }

    default_lyrics_bounds(monitors)
}

fn emit_desktop_lyrics_state(app: &AppHandle, open: bool, locked: bool) {
    let _ = DesktopLyricsStateEvent { open, locked }.emit(app);
    let _ = DesktopLyricsLockEvent { locked }.emit(app);
}

fn capture_lyrics_window_bounds(win: &WebviewWindow) -> Option<WindowBounds> {
    let pos = win.outer_position().ok()?;
    let size = win.inner_size().ok()?;
    let scale = win.scale_factor().unwrap_or(1.0);
    let logical = size.to_logical::<u32>(scale);
    let (width, height) = clamp_lyrics_size(logical.width, logical.height);
    Some(WindowBounds {
        x: pos.x,
        y: pos.y,
        width,
        height,
    })
}

/// 按需创建或销毁独立透明桌面悬浮歌词 WebView 窗口（关闭即销毁以释放内存）。
///
/// # 参数
/// - `app`：Tauri 应用句柄
/// - `prefs`：偏好状态容器
/// - `state`：窗口模式状态容器
/// - `open`：`true` 创建并展示，`false` 保存坐标/尺寸并销毁
///
/// # 返回值
/// - `Result<DesktopWindowStateSnapshot, String>`：最新窗口状态
pub fn set_desktop_lyrics_open(
    app: &AppHandle,
    prefs: &DesktopPrefsState,
    state: &DesktopWindowState,
    open: bool,
) -> Result<DesktopWindowStateSnapshot, String> {
    if !open {
        if let Some(win) = app.get_webview_window(DESKTOP_LYRICS_WINDOW_LABEL) {
            if let Some(bounds) = capture_lyrics_window_bounds(&win) {
                let _ = prefs.save_lyrics_bounds(bounds);
            } else if let Ok(pos) = win.outer_position() {
                let _ = prefs.save_lyrics_position(WindowPosition { x: pos.x, y: pos.y });
            }
            let _ = win.close();
        }
        let next = state.update(|s| {
            s.desktop_lyrics_open = false;
            s.desktop_lyrics_locked = false;
        });
        emit_desktop_lyrics_state(app, false, false);
        return Ok(next);
    }

    if let Some(existing) = app.get_webview_window(DESKTOP_LYRICS_WINDOW_LABEL) {
        let _ = existing.show();
        let next = state.update(|s| {
            s.desktop_lyrics_open = true;
        });
        emit_desktop_lyrics_state(app, next.desktop_lyrics_open, next.desktop_lyrics_locked);
        return Ok(next);
    }

    let monitors = collect_monitor_rects(app);
    let pref_snap = prefs.snapshot();
    let bounds = resolve_lyrics_window_bounds(
        pref_snap.lyrics_bounds,
        pref_snap.lyrics_position,
        &monitors,
    );

    let win = WebviewWindowBuilder::new(
        app,
        DESKTOP_LYRICS_WINDOW_LABEL,
        WebviewUrl::App("/?window=desktop-lyrics".into()),
    )
    .title("Melo 桌面歌词")
    .inner_size(f64::from(bounds.width), f64::from(bounds.height))
    .min_inner_size(f64::from(LYRICS_MIN_WIDTH), f64::from(LYRICS_MIN_HEIGHT))
    .max_inner_size(f64::from(LYRICS_MAX_WIDTH), f64::from(LYRICS_MAX_HEIGHT))
    .decorations(false)
    .transparent(true)
    .always_on_top(true)
    .skip_taskbar(true)
    .resizable(true)
    .shadow(false)
    .build()
    .map_err(|err| format!("create desktop lyrics window failed: {err}"))?;

    let _ = win.set_position(PhysicalPosition::new(bounds.x, bounds.y));

    let tracked_bounds = Arc::new(Mutex::new(bounds));
    let last_saved_at = Arc::new(Mutex::new(Instant::now()));
    let app_for_event = app.clone();
    let win_for_event = win.clone();
    win.on_window_event(move |event| match event {
        WindowEvent::Moved(pos) => {
            let snapshot = if let Ok(mut guard) = tracked_bounds.lock() {
                guard.x = pos.x;
                guard.y = pos.y;
                Some(*guard)
            } else {
                None
            };
            if let Some(current) = snapshot {
                let should_persist = last_saved_at
                    .lock()
                    .map(|mut ts| {
                        if ts.elapsed() >= LYRICS_BOUNDS_SAVE_INTERVAL {
                            *ts = Instant::now();
                            true
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false);
                if should_persist
                    && let Some(prefs_state) = app_for_event.try_state::<DesktopPrefsState>()
                {
                    let _ = prefs_state.save_lyrics_bounds(current);
                }
            }
        }
        WindowEvent::Resized(size) => {
            if size.width == 0 || size.height == 0 {
                return;
            }
            let scale = win_for_event.scale_factor().unwrap_or(1.0);
            let logical = size.to_logical::<u32>(scale);
            let (width, height) = clamp_lyrics_size(logical.width, logical.height);
            let snapshot = if let Ok(mut guard) = tracked_bounds.lock() {
                guard.width = width;
                guard.height = height;
                Some(*guard)
            } else {
                None
            };
            if let Some(current) = snapshot {
                let should_persist = last_saved_at
                    .lock()
                    .map(|mut ts| {
                        if ts.elapsed() >= LYRICS_BOUNDS_SAVE_INTERVAL {
                            *ts = Instant::now();
                            true
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false);
                if should_persist
                    && let Some(prefs_state) = app_for_event.try_state::<DesktopPrefsState>()
                {
                    let _ = prefs_state.save_lyrics_bounds(current);
                }
            }
        }
        WindowEvent::CloseRequested { .. } | WindowEvent::Destroyed => {
            if let Ok(current) = tracked_bounds.lock().map(|g| *g)
                && let Some(prefs_state) = app_for_event.try_state::<DesktopPrefsState>()
            {
                let _ = prefs_state.save_lyrics_bounds(current);
            }
            if let Some(win_state) = app_for_event.try_state::<DesktopWindowState>() {
                let prev = win_state.snapshot();
                if prev.desktop_lyrics_open || prev.desktop_lyrics_locked {
                    let _ = win_state.update(|s| {
                        s.desktop_lyrics_open = false;
                        s.desktop_lyrics_locked = false;
                    });
                    emit_desktop_lyrics_state(&app_for_event, false, false);
                }
            }
        }
        _ => {}
    });

    let next = state.update(|s| {
        s.desktop_lyrics_open = true;
        s.desktop_lyrics_locked = false;
    });
    emit_desktop_lyrics_state(app, true, false);
    Ok(next)
}

/// 切换独立桌面悬浮歌词窗口的鼠标穿透锁定状态（托盘与主界面/迷你胶囊双入口共用）。
///
/// # 参数
/// - `app`：Tauri 应用句柄
/// - `state`：窗口模式状态容器
/// - `locked`：`true` 开启鼠标穿透，`false` 解锁恢复可交互
///
/// # 返回值
/// - `Result<DesktopWindowStateSnapshot, String>`：最新窗口状态
pub fn set_desktop_lyrics_locked(
    app: &AppHandle,
    state: &DesktopWindowState,
    locked: bool,
) -> Result<DesktopWindowStateSnapshot, String> {
    if let Some(win) = app.get_webview_window(DESKTOP_LYRICS_WINDOW_LABEL) {
        win.set_ignore_cursor_events(locked)
            .map_err(|err| format!("set desktop lyrics click-through failed: {err}"))?;
        let next = state.update(|s| {
            s.desktop_lyrics_open = true;
            s.desktop_lyrics_locked = locked;
        });
        emit_desktop_lyrics_state(app, true, locked);
        return Ok(next);
    }

    let next = state.update(|s| {
        s.desktop_lyrics_open = false;
        s.desktop_lyrics_locked = false;
    });
    emit_desktop_lyrics_state(app, false, false);
    Ok(next)
}
