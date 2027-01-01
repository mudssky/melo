//! 桌面端单 WebView 迷你胶囊形态变换、多屏安全磁吸定位、4 档 WebView 内存治理生命周期、
//! WebUI 无头托盘模式与按需透明穿透桌面歌词窗口管理。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{
    AppHandle, LogicalSize, Manager, PhysicalPosition, Theme, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent,
};
use tauri_specta::Event;

use crate::config::{
    DesktopPrefs, DesktopPrefsState, DesktopWindowMemoryPolicy, WindowBounds, WindowPosition,
    clamp_idle_destroy_minutes, resolve_active_server_target, resolve_active_webui_url,
};
use crate::daemon::DaemonState;
use crate::events::{
    DesktopLyricsLockEvent, DesktopLyricsStateEvent, DesktopMediaAction, DesktopMediaActionEvent,
    DesktopTrayAction, DesktopTrayActionEvent, DesktopWindowModeEvent,
};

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

/// 可即时取消的闲置销毁计时器状态（通过代际号 + `Condvar` 保证取消后等待线程立刻退出、零泄漏）。
struct IdleTimerState {
    generation: u64,
    pending: bool,
}

/// 闲置自动销毁主 WebView 计时器控制器。
#[derive(Clone)]
pub struct IdleDestroyTimer {
    shared: Arc<(Mutex<IdleTimerState>, Condvar)>,
}

impl Default for IdleDestroyTimer {
    fn default() -> Self {
        Self::new()
    }
}

impl IdleDestroyTimer {
    /// 构造空闲状态的计时器控制器。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Self`：初始控制器
    pub fn new() -> Self {
        Self {
            shared: Arc::new((
                Mutex::new(IdleTimerState {
                    generation: 0,
                    pending: false,
                }),
                Condvar::new(),
            )),
        }
    }

    /// 武装一次新的闲置倒计时；若之前存在未到期的倒计时，自动作废并立即唤醒旧等待线程退出。
    ///
    /// # 参数
    /// - `delay`：倒计时等待时长
    /// - `on_fire`：仅当倒计时自然到期且未被取消或覆写时执行的回调
    ///
    /// # 返回值
    /// - `u64`：本次倒计时的代际编号
    pub fn arm<F>(&self, delay: Duration, on_fire: F) -> u64
    where
        F: FnOnce() + Send + 'static,
    {
        let (lock, cvar) = &*self.shared;
        let target_gen = {
            let mut guard = match lock.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.generation = guard.generation.wrapping_add(1);
            guard.pending = true;
            let generation = guard.generation;
            // 通知上一代等待线程立即退出，避免反复开关窗口残留多个阻塞线程
            cvar.notify_all();
            generation
        };

        let shared = Arc::clone(&self.shared);
        std::thread::spawn(move || {
            let deadline = Instant::now() + delay;
            let (lock, cvar) = &*shared;
            let mut guard = match lock.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            loop {
                if !guard.pending || guard.generation != target_gen {
                    return;
                }
                let now = Instant::now();
                if now >= deadline {
                    guard.pending = false;
                    break;
                }
                let remaining = deadline.saturating_duration_since(now);
                let (next_guard, _) = match cvar.wait_timeout(guard, remaining) {
                    Ok(res) => res,
                    Err(poisoned) => poisoned.into_inner(),
                };
                guard = next_guard;
            }
            drop(guard);
            on_fire();
        });

        target_gen
    }

    /// 取消当前挂起的闲置倒计时并唤醒等待线程立刻退出。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `bool`：取消前确实存在挂起倒计时返回 `true`
    pub fn cancel(&self) -> bool {
        let (lock, cvar) = &*self.shared;
        let mut guard = match lock.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        if !guard.pending {
            return false;
        }
        guard.generation = guard.generation.wrapping_add(1);
        guard.pending = false;
        cvar.notify_all();
        true
    }

    /// 查询当前是否有尚未触发的闲置倒计时。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `bool`：挂起中返回 `true`
    pub fn is_pending(&self) -> bool {
        let (lock, _) = &*self.shared;
        lock.lock().map(|g| g.pending).unwrap_or(false)
    }
}

/// 主窗口收到关闭请求（`CloseRequested`）时的纯决策动作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseWindowAction {
    /// 允许窗口正常关闭/退出（未开启 `close_to_tray` 或已进入显式退出流程）。
    AllowClose,
    /// 仅隐藏主窗口到系统托盘（保留 WebView 实例）。
    HideOnly,
    /// 隐藏主窗口并武装闲置自动销毁倒计时。
    HideAndArmIdleDestroy { delay_minutes: u32 },
    /// 立即保存窗口几何并销毁主 WebView 释放渲染进程内存。
    DestroyImmediately,
    /// 原策略需立即销毁 WebView，但当前浏览器 `<audio>` 正在播放，自动降级为仅隐藏以免断播。
    FallbackHideForBrowserAudio,
}

/// 纯函数决策：当主窗口触发 `CloseRequested` 时应执行何种生命周期动作。
///
/// # 参数
/// - `prefs`：当前桌面偏好快照
/// - `is_quitting`：是否处于显式退出流程
/// - `browser_audio_active`：当前是否正在使用主 WebView 内浏览器 `<audio>` 播放音乐
///
/// # 返回值
/// - `CloseWindowAction`：目标执行动作
pub fn resolve_close_action(
    prefs: &DesktopPrefs,
    is_quitting: bool,
    browser_audio_active: bool,
) -> CloseWindowAction {
    if is_quitting || !prefs.close_to_tray {
        return CloseWindowAction::AllowClose;
    }

    match prefs.window_memory_policy {
        DesktopWindowMemoryPolicy::HideToTray => CloseWindowAction::HideOnly,
        DesktopWindowMemoryPolicy::IdleDestroyWebview => CloseWindowAction::HideAndArmIdleDestroy {
            delay_minutes: clamp_idle_destroy_minutes(prefs.idle_destroy_minutes),
        },
        DesktopWindowMemoryPolicy::DestroyOnClose | DesktopWindowMemoryPolicy::WebuiTrayOnly => {
            if browser_audio_active {
                CloseWindowAction::FallbackHideForBrowserAudio
            } else {
                CloseWindowAction::DestroyImmediately
            }
        }
    }
}

/// 纯函数判定：闲置倒计时到期时是否仍满足安全销毁主 WebView 的全部前提。
///
/// # 参数
/// - `policy`：当前生效的窗口内存策略
/// - `is_quitting`：应用是否已进入退出流程
/// - `is_window_visible`：主窗口此刻是否已重新可见
/// - `browser_audio_active`：此刻浏览器 `<audio>` 是否处于播放中
///
/// # 返回值
/// - `bool`：允许销毁主 WebView 时返回 `true`
pub fn should_destroy_on_idle_timeout(
    policy: DesktopWindowMemoryPolicy,
    is_quitting: bool,
    is_window_visible: bool,
    browser_audio_active: bool,
) -> bool {
    !is_quitting
        && policy == DesktopWindowMemoryPolicy::IdleDestroyWebview
        && !is_window_visible
        && !browser_audio_active
}

/// 纯函数判定：当所有窗口被销毁触发 `RunEvent::ExitRequested` 时，是否应阻止进程退出以保活托盘与后台服务。
///
/// # 参数
/// - `prefs`：当前桌面偏好快照
/// - `is_quitting`：是否显式触发了「退出 Melo」或「重启 Melo」
///
/// # 返回值
/// - `bool`：需要保持后台托盘进程存活时返回 `true`
pub fn should_keep_process_alive_on_zero_windows(prefs: &DesktopPrefs, is_quitting: bool) -> bool {
    if is_quitting {
        return false;
    }
    match prefs.window_memory_policy {
        DesktopWindowMemoryPolicy::WebuiTrayOnly => true,
        DesktopWindowMemoryPolicy::IdleDestroyWebview
        | DesktopWindowMemoryPolicy::DestroyOnClose => prefs.close_to_tray,
        DesktopWindowMemoryPolicy::HideToTray => false,
    }
}

/// 解析无主 WebView 状态下，桌面播控动作对应的活跃服务端 HTTP 端点与可选 Bearer Token。
///
/// # 参数
/// - `prefs`：当前桌面偏好快照
/// - `daemon_base_url`：本机 daemon sidecar 基础地址
/// - `action`：待派发的播控动作
///
/// # 返回值
/// - `(String, Option<String>)`：完整 POST 请求 URL 与可选 Bearer Token
pub fn resolve_headless_media_endpoint(
    prefs: &DesktopPrefs,
    daemon_base_url: &str,
    action: DesktopMediaAction,
) -> (String, Option<String>) {
    let (base, token) = resolve_active_server_target(prefs, daemon_base_url);
    let path = match action {
        DesktopMediaAction::PlayPause => "/api/player/toggle",
        DesktopMediaAction::Play => "/api/player/play",
        DesktopMediaAction::Pause => "/api/player/pause",
        DesktopMediaAction::Stop => "/api/player/stop",
        DesktopMediaAction::Next => "/api/player/next",
        DesktopMediaAction::Previous => "/api/player/prev",
    };
    (format!("{base}{path}"), token)
}

/// 托管在 Tauri State 中的桌面窗口模式与 WebView 生命周期状态。
pub struct DesktopWindowState {
    inner: Mutex<DesktopWindowStateSnapshot>,
    /// 前端汇报的浏览器 `<audio>` 活跃播放标志，避免销毁正在出声的 WebView。
    active_output_is_browser: AtomicBool,
    /// 闲置自动释放主 WebView 的可取消计时器。
    idle_timer: IdleDestroyTimer,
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
            active_output_is_browser: AtomicBool::new(false),
            idle_timer: IdleDestroyTimer::new(),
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

    /// 更新「当前是否正在使用主 WebView 内浏览器 `<audio>` 播放」标志。
    ///
    /// # 参数
    /// - `active`：浏览器 `<audio>` 正在播放时为 `true`
    ///
    /// # 返回值
    /// - 无
    pub fn set_browser_audio_active(&self, active: bool) {
        self.active_output_is_browser
            .store(active, Ordering::SeqCst);
    }

    /// 读取浏览器 `<audio>` 活跃播放标志。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `bool`：浏览器 `<audio>` 正在播放时为 `true`
    pub fn is_browser_audio_active(&self) -> bool {
        self.active_output_is_browser.load(Ordering::SeqCst)
    }

    /// 取消当前挂起的闲置自动销毁主 WebView 倒计时。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `bool`：取消前存在挂起倒计时返回 `true`
    pub fn cancel_idle_destroy_timer(&self) -> bool {
        self.idle_timer.cancel()
    }

    /// 查询当前是否存在挂起的闲置自动销毁倒计时。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `bool`：存在挂起倒计时返回 `true`
    pub fn has_pending_idle_destroy(&self) -> bool {
        self.idle_timer.is_pending()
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

/// 保存主窗口当前的尺寸与坐标（仅在非迷你模式下记录，防止迷你胶囊尺寸污染主窗尺寸）。
///
/// # 参数
/// - `window`：主窗口句柄
/// - `prefs`：偏好状态容器
/// - `state`：窗口模式状态容器
///
/// # 返回值
/// - 无
pub fn save_main_window_bounds(
    window: &WebviewWindow,
    prefs: &DesktopPrefsState,
    state: &DesktopWindowState,
) {
    if state.snapshot().mini_mode {
        return;
    }
    if let (Ok(pos), Ok(size)) = (window.outer_position(), window.inner_size()) {
        let _ = prefs.save_main_bounds(WindowBounds {
            x: pos.x,
            y: pos.y,
            width: size.width.max(MAIN_MIN_WIDTH),
            height: size.height.max(MAIN_MIN_HEIGHT),
        });
    }
}

/// 应用启动阶段根据 `window_memory_policy` 决定主窗口初始可见性：
/// - `WebuiTrayOnly`：销毁初始主窗口，保持无头托盘驻留；
/// - 其余策略：若有保存的 `main_bounds` 则夹紧后恢复尺寸与位置，并显示聚焦主窗口。
///
/// # 参数
/// - `app`：Tauri 应用句柄
/// - `prefs`：偏好状态容器
/// - `state`：窗口模式状态容器
///
/// # 返回值
/// - 无
pub fn apply_startup_window_policy(
    app: &AppHandle,
    prefs: &DesktopPrefsState,
    state: &DesktopWindowState,
) {
    let snapshot = prefs.snapshot();
    if snapshot.window_memory_policy == DesktopWindowMemoryPolicy::WebuiTrayOnly {
        if let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) {
            let _ = window.destroy();
            log::info!("started in webui_tray_only mode; destroyed initial main webview window");
        }
        return;
    }

    if let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) {
        if let Some(bounds) = snapshot.main_bounds {
            let width = bounds.width.max(MAIN_MIN_WIDTH);
            let height = bounds.height.max(MAIN_MIN_HEIGHT);
            let _ = window.set_size(LogicalSize::new(f64::from(width), f64::from(height)));
            let monitors = collect_monitor_rects(app);
            let safe_pos = clamp_position_to_monitors(
                WindowPosition {
                    x: bounds.x,
                    y: bounds.y,
                },
                width,
                height,
                &monitors,
            );
            let _ = window.set_position(PhysicalPosition::new(safe_pos.x, safe_pos.y));
        }
        let _ = state.cancel_idle_destroy_timer();
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// 确保主窗口存在且可见聚焦；若主 WebView 已被销毁释放，按保存的几何信息动态按需重建。
///
/// 说明：应用级 `Builder::on_window_event` 钩子会自动覆盖新创建的 `main` 窗口（包含 `CloseRequested` 与文件拖拽）。
///
/// # 参数
/// - `app`：Tauri 应用句柄
/// - `prefs`：偏好状态容器
/// - `state`：窗口模式状态容器
///
/// # 返回值
/// - `Result<WebviewWindow, String>`：已恢复或新建的主窗口句柄
pub fn ensure_main_window(
    app: &AppHandle,
    prefs: &DesktopPrefsState,
    state: &DesktopWindowState,
) -> Result<WebviewWindow, String> {
    state.cancel_idle_destroy_timer();

    if let Some(existing) = app.get_webview_window(MAIN_WINDOW_LABEL) {
        let _ = existing.unminimize();
        let _ = existing.show();
        let _ = existing.set_focus();
        return Ok(existing);
    }

    let saved_bounds = prefs.snapshot().main_bounds;
    let width = saved_bounds
        .map(|b| b.width.max(MAIN_MIN_WIDTH))
        .unwrap_or(MAIN_DEFAULT_WIDTH);
    let height = saved_bounds
        .map(|b| b.height.max(MAIN_MIN_HEIGHT))
        .unwrap_or(MAIN_DEFAULT_HEIGHT);

    let mut builder =
        WebviewWindowBuilder::new(app, MAIN_WINDOW_LABEL, WebviewUrl::App("index.html".into()))
            .title("Melo")
            .inner_size(f64::from(width), f64::from(height))
            .min_inner_size(f64::from(MAIN_MIN_WIDTH), f64::from(MAIN_MIN_HEIGHT))
            .resizable(true)
            .fullscreen(false)
            .transparent(true)
            .theme(Some(Theme::Dark));

    let safe_pos = if let Some(bounds) = saved_bounds {
        let monitors = collect_monitor_rects(app);
        let clamped = clamp_position_to_monitors(
            WindowPosition {
                x: bounds.x,
                y: bounds.y,
            },
            width,
            height,
            &monitors,
        );
        builder = builder.position(f64::from(clamped.x), f64::from(clamped.y));
        Some(clamped)
    } else {
        builder = builder.center();
        None
    };

    let window = builder
        .build()
        .map_err(|err| format!("recreate main window failed: {err}"))?;

    if let Some(pos) = safe_pos {
        let _ = window.set_position(PhysicalPosition::new(pos.x, pos.y));
    }

    let _ = state.update(|s| {
        s.mini_mode = false;
        s.mini_playlist_expanded = false;
    });
    let _ = window.show();
    let _ = window.set_focus();
    Ok(window)
}

/// 保存主窗口几何位置并销毁主 WebView 释放渲染进程内存。
///
/// # 参数
/// - `app`：Tauri 应用句柄
/// - `prefs`：偏好状态容器
/// - `state`：窗口模式状态容器
///
/// # 返回值
/// - `bool`：主窗口原本存在且已触发销毁返回 `true`
pub fn destroy_main_window(
    app: &AppHandle,
    prefs: &DesktopPrefsState,
    state: &DesktopWindowState,
) -> bool {
    state.cancel_idle_destroy_timer();
    let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) else {
        return false;
    };
    save_main_window_bounds(&window, prefs, state);
    state.set_browser_audio_active(false);
    let _ = state.update(|s| {
        s.mini_mode = false;
        s.mini_playlist_expanded = false;
    });
    if let Err(err) = window.destroy() {
        log::warn!("destroy main webview window failed: {err}");
        return false;
    }
    log::info!("main webview window destroyed to reclaim renderer memory");
    true
}

/// 武装一次闲置自动释放主 WebView 倒计时：到期时若窗口仍隐藏、未退出且无浏览器 `<audio>` 播放则销毁主窗口。
///
/// # 参数
/// - `app`：Tauri 应用句柄
/// - `state`：窗口模式状态容器
/// - `delay`：倒计时等待时长
///
/// # 返回值
/// - 无
pub fn arm_main_window_idle_destroy(app: &AppHandle, state: &DesktopWindowState, delay: Duration) {
    let app_handle = app.clone();
    let _ = state.idle_timer.arm(delay, move || {
        let Some(prefs) = app_handle.try_state::<DesktopPrefsState>() else {
            return;
        };
        let Some(win_state) = app_handle.try_state::<DesktopWindowState>() else {
            return;
        };
        let Some(window) = app_handle.get_webview_window(MAIN_WINDOW_LABEL) else {
            return;
        };
        let is_visible = window.is_visible().unwrap_or(false);
        let policy = prefs.snapshot().window_memory_policy;
        let is_quitting = prefs.is_quitting();
        let browser_audio = win_state.is_browser_audio_active();
        if should_destroy_on_idle_timeout(policy, is_quitting, is_visible, browser_audio) {
            destroy_main_window(&app_handle, prefs.inner(), win_state.inner());
        } else {
            log::debug!(
                "skip idle webview destroy (policy={policy:?}, quitting={is_quitting}, visible={is_visible}, browser_audio={browser_audio})"
            );
        }
    });
}

/// 执行主窗口关闭请求的策略决策与副作用（调用方在非 `AllowClose` 时需 `api.prevent_close()`）。
///
/// # 参数
/// - `app`：Tauri 应用句柄
/// - `window`：触发关闭的主窗口句柄
/// - `prefs`：偏好状态容器
/// - `state`：窗口模式状态容器
///
/// # 返回值
/// - `CloseWindowAction`：已执行的动作分类
pub fn handle_main_window_close_requested(
    app: &AppHandle,
    window: &WebviewWindow,
    prefs: &DesktopPrefsState,
    state: &DesktopWindowState,
) -> CloseWindowAction {
    let snapshot = prefs.snapshot();
    let action = resolve_close_action(
        &snapshot,
        prefs.is_quitting(),
        state.is_browser_audio_active(),
    );

    match action {
        CloseWindowAction::AllowClose => {
            state.cancel_idle_destroy_timer();
        }
        CloseWindowAction::HideOnly => {
            state.cancel_idle_destroy_timer();
            save_main_window_bounds(window, prefs, state);
            let _ = window.hide();
        }
        CloseWindowAction::HideAndArmIdleDestroy { delay_minutes } => {
            save_main_window_bounds(window, prefs, state);
            let _ = window.hide();
            arm_main_window_idle_destroy(
                app,
                state,
                Duration::from_secs(u64::from(delay_minutes) * 60),
            );
        }
        CloseWindowAction::FallbackHideForBrowserAudio => {
            state.cancel_idle_destroy_timer();
            save_main_window_bounds(window, prefs, state);
            log::info!(
                "browser <audio> is actively playing; falling back to hide() instead of destroying main webview"
            );
            let _ = DesktopTrayActionEvent {
                action: DesktopTrayAction::BrowserAudioProtectedHide,
            }
            .emit(app);
            let _ = window.hide();
        }
        CloseWindowAction::DestroyImmediately => {
            let _ = destroy_main_window(app, prefs, state);
        }
    }

    action
}

/// 在系统默认浏览器中打开当前活跃服务端的 Melo WebUI。
///
/// # 参数
/// - `app`：Tauri 应用句柄
///
/// # 返回值
/// - `Result<String, String>`：已打开的 WebUI URL
pub fn open_webui_in_browser(app: &AppHandle) -> Result<String, String> {
    let prefs = app
        .try_state::<DesktopPrefsState>()
        .map(|s| s.snapshot())
        .unwrap_or_default();
    let daemon_base = app
        .try_state::<DaemonState>()
        .map(|d| d.base_url())
        .unwrap_or_else(|| crate::daemon::DEFAULT_DAEMON_BASE_URL.to_string());
    let url = resolve_active_webui_url(&prefs, &daemon_base);
    open::that(&url).map_err(|err| format!("open webui in browser failed ({url}): {err}"))?;
    Ok(url)
}

/// 一键切入「纯 WebUI 省内存托盘模式」：持久化策略、保护浏览器播放并释放主 WebView、按需关闭歌词窗并打开浏览器 WebUI。
///
/// # 参数
/// - `app`：Tauri 应用句柄
/// - `prefs`：偏好状态容器
/// - `daemon`：daemon 状态容器
/// - `state`：窗口模式状态容器
/// - `open_browser`：切入后是否立即在系统默认浏览器打开当前 WebUI
///
/// # 返回值
/// - `Result<DesktopPrefs, String>`：更新后的最新偏好快照
pub fn enter_webui_tray_mode(
    app: &AppHandle,
    prefs: &DesktopPrefsState,
    daemon: &DaemonState,
    state: &DesktopWindowState,
    open_browser: bool,
) -> Result<DesktopPrefs, String> {
    let updated =
        prefs.set_window_memory_policy(DesktopWindowMemoryPolicy::WebuiTrayOnly, None, None)?;

    if state.is_browser_audio_active() {
        log::info!(
            "entering webui_tray_only while browser <audio> is playing; hiding main window instead of destroying"
        );
        if let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) {
            save_main_window_bounds(&window, prefs, state);
            let _ = window.hide();
        }
        let _ = DesktopTrayActionEvent {
            action: DesktopTrayAction::BrowserAudioProtectedHide,
        }
        .emit(app);
    } else {
        let _ = destroy_main_window(app, prefs, state);
    }

    if updated.close_lyrics_on_webui_mode {
        let _ = set_desktop_lyrics_open(app, prefs, state, false);
    }

    if open_browser {
        let url = resolve_active_webui_url(&updated, &daemon.base_url());
        if let Err(err) = open::that(&url) {
            log::warn!("open webui in browser failed ({url}): {err}");
        }
    }

    Ok(updated)
}

/// 从纯 WebUI 省内存模式或已释放 WebView 状态恢复桌面主窗口：
/// - 若当前策略为 `WebuiTrayOnly`，同步切回 `HideToTray` 以便下次启动正常展示桌面主窗；
/// - 若主 WebView 已销毁，按保存的窗口尺寸与位置动态重建并聚焦。
///
/// # 参数
/// - `app`：Tauri 应用句柄
/// - `prefs`：偏好状态容器
/// - `state`：窗口模式状态容器
///
/// # 返回值
/// - `Result<DesktopPrefs, String>`：更新后的最新偏好快照
pub fn restore_desktop_window(
    app: &AppHandle,
    prefs: &DesktopPrefsState,
    state: &DesktopWindowState,
) -> Result<DesktopPrefs, String> {
    let current = prefs.snapshot();
    let updated = if current.window_memory_policy == DesktopWindowMemoryPolicy::WebuiTrayOnly {
        prefs.set_window_memory_policy(DesktopWindowMemoryPolicy::HideToTray, None, None)?
    } else {
        current
    };
    let _ = ensure_main_window(app, prefs, state)?;
    Ok(updated)
}

/// 统一派发桌面播控动作（来源：系统托盘、全局媒体键、OS 媒体中心、桌面歌词窗）：
/// - 主 WebView 存在时发送强类型 `DesktopMediaActionEvent` 由前端协同处理；
/// - 主 WebView 不存在（已被销毁或处于纯 WebUI 托盘模式）时，除广播事件外自动向当前活跃 Melo 服务端
///   发起 `/api/player/{toggle,play,pause,stop,next,prev}` 请求，保证无头托盘态播控不断链、不 panic。
///
/// # 参数
/// - `app`：Tauri 应用句柄
/// - `action`：目标播控动作
///
/// # 返回值
/// - 无
pub fn dispatch_media_action(app: &AppHandle, action: DesktopMediaAction) {
    // 1. 若进程内嵌原生播放器正在接管队列，直接由 Rust 引擎处理（即使主 WebView 已销毁也零断链）
    if let Some(native) = app.try_state::<crate::native_player::NativePlayerState>()
        && native.handle_media_action(action)
    {
        return;
    }

    // 2. 转发前端（浏览器 `<audio>` 或显式远端扬声器模式）
    let _ = DesktopMediaActionEvent { action }.emit(app);

    if app.get_webview_window(MAIN_WINDOW_LABEL).is_some() {
        return;
    }

    // 3. 主 WebView 不存在且原生播放器空闲时，回退至活跃服务端 HTTP 播控接口
    let prefs = app
        .try_state::<DesktopPrefsState>()
        .map(|s| s.snapshot())
        .unwrap_or_default();
    let daemon_base = app
        .try_state::<DaemonState>()
        .map(|d| d.base_url())
        .unwrap_or_else(|| crate::daemon::DEFAULT_DAEMON_BASE_URL.to_string());
    let (url, token) = resolve_headless_media_endpoint(&prefs, &daemon_base, action);

    tauri::async_runtime::spawn(async move {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(3))
            .build();
        let Ok(client) = client else {
            return;
        };
        let mut req = client.post(&url);
        if let Some(bearer) = token {
            req = req.bearer_auth(bearer);
        }
        if let Err(err) = req.send().await {
            log::debug!("headless media action dispatch to {url} skipped: {err}");
        }
    });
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
    let window = ensure_main_window(app, prefs, state)?;

    // 若主窗口正处于原生全屏态，先退出全屏再变形为迷你胶囊，避免 macOS/Windows 将迷你窗困在全屏空间
    let was_fullscreen = window.is_fullscreen().unwrap_or(false);
    if was_fullscreen {
        let _ = window.set_fullscreen(false);
    }

    // 离开主窗前记住完整尺寸与位置（全屏态不覆盖常规窗口尺寸）
    if !state.snapshot().mini_mode
        && !was_fullscreen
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
    let _ = window.unminimize();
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
    let window = ensure_main_window(app, prefs, state)?;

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
    let _ = window.unminimize();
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
