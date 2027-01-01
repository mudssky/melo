use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use crate::config::{
    ConnectionMode, DesktopPrefs, DesktopWindowMemoryPolicy, RemoteServerProfile, WindowBounds,
    WindowPosition,
};
use crate::events::DesktopMediaAction;

use super::{
    CloseWindowAction, EDGE_SNAP_THRESHOLD, IdleDestroyTimer, LYRICS_DEFAULT_BOTTOM_MARGIN,
    LYRICS_DEFAULT_HEIGHT, LYRICS_DEFAULT_WIDTH, LYRICS_MAX_HEIGHT, LYRICS_MAX_WIDTH,
    LYRICS_MIN_HEIGHT, LYRICS_MIN_WIDTH, MAIN_DEFAULT_HEIGHT, MAIN_DEFAULT_WIDTH, MINI_HEIGHT,
    MINI_PEEK_WIDTH, MINI_WIDTH, MonitorRect, clamp_lyrics_size, clamp_position_to_monitors,
    compute_right_edge_docked_position, default_lyrics_bounds, is_docked_to_right_edge,
    resolve_close_action, resolve_headless_media_endpoint, resolve_lyrics_window_bounds,
    sanitize_main_window_logical_size, scale_logical_px, should_destroy_on_idle_timeout,
    should_keep_process_alive_on_zero_windows, snap_position_to_edges,
};

#[test]
fn clamp_position_falls_back_to_primary_when_secondary_monitor_disconnected() {
    let primary = MonitorRect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    };
    // 模拟之前停靠在右侧副屏（x=2400），副屏断开后仅剩主屏
    let offscreen = WindowPosition { x: 2400, y: 200 };
    let safe = clamp_position_to_monitors(offscreen, MINI_WIDTH, MINI_HEIGHT, &[primary]);
    assert!(safe.x >= 0 && safe.x + MINI_WIDTH as i32 <= 1920);
    assert!(safe.y >= 0 && safe.y + MINI_HEIGHT as i32 <= 1080);

    // 若两块显示器都在，则保留在副屏内
    let secondary = MonitorRect {
        x: 1920,
        y: 0,
        width: 1920,
        height: 1080,
    };
    let kept =
        clamp_position_to_monitors(offscreen, MINI_WIDTH, MINI_HEIGHT, &[primary, secondary]);
    assert_eq!(kept, offscreen);
}

#[test]
fn snap_position_to_edges_magnetically_aligns_near_screen_borders() {
    let monitor = MonitorRect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    };

    // 贴近左上角（距离 <= 18px）自动吸边到 (0, 0)
    let top_left = snap_position_to_edges(
        WindowPosition { x: 12, y: 15 },
        MINI_WIDTH,
        MINI_HEIGHT,
        monitor,
        EDGE_SNAP_THRESHOLD,
    );
    assert_eq!(top_left, WindowPosition { x: 0, y: 0 });

    // 贴近右下角自动吸边到 (1920-340, 1080-68)
    let bottom_right = snap_position_to_edges(
        WindowPosition { x: 1570, y: 1002 },
        MINI_WIDTH,
        MINI_HEIGHT,
        monitor,
        EDGE_SNAP_THRESHOLD,
    );
    assert_eq!(
        bottom_right,
        WindowPosition {
            x: 1920 - MINI_WIDTH as i32,
            y: 1080 - MINI_HEIGHT as i32,
        }
    );

    // 屏幕中央不磁吸
    let mid = WindowPosition { x: 600, y: 400 };
    assert_eq!(
        snap_position_to_edges(mid, MINI_WIDTH, MINI_HEIGHT, monitor, EDGE_SNAP_THRESHOLD),
        mid
    );
}

#[test]
fn clamp_lyrics_size_enforces_min_and_max_bounds() {
    assert_eq!(
        clamp_lyrics_size(120, 40),
        (LYRICS_MIN_WIDTH, LYRICS_MIN_HEIGHT)
    );
    assert_eq!(
        clamp_lyrics_size(2400, 900),
        (LYRICS_MAX_WIDTH, LYRICS_MAX_HEIGHT)
    );
    assert_eq!(clamp_lyrics_size(680, 140), (680, 140));
}

#[test]
fn default_lyrics_bounds_centers_above_primary_bottom_bar() {
    let primary = MonitorRect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    };
    let bounds = default_lyrics_bounds(&[primary]);
    assert_eq!(bounds.width, LYRICS_DEFAULT_WIDTH);
    assert_eq!(bounds.height, LYRICS_DEFAULT_HEIGHT);
    assert_eq!(bounds.x, (1920 - LYRICS_DEFAULT_WIDTH as i32) / 2);
    assert_eq!(
        bounds.y,
        1080 - LYRICS_DEFAULT_HEIGHT as i32 - LYRICS_DEFAULT_BOTTOM_MARGIN
    );

    // 无显示器信息时回退非负默认坐标
    let empty_fallback = default_lyrics_bounds(&[]);
    assert_eq!(empty_fallback.width, LYRICS_DEFAULT_WIDTH);
    assert_eq!(empty_fallback.height, LYRICS_DEFAULT_HEIGHT);
    assert!(empty_fallback.x >= 0 && empty_fallback.y >= 0);
}

#[test]
fn resolve_lyrics_window_bounds_restores_clamped_bounds_and_handles_disconnected_monitor() {
    let primary = MonitorRect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    };
    let secondary = MonitorRect {
        x: 1920,
        y: 0,
        width: 1920,
        height: 1080,
    };

    // 1. 既无 bounds 也无 position -> 回退主屏底部居中
    assert_eq!(
        resolve_lyrics_window_bounds(None, None, &[primary]),
        default_lyrics_bounds(&[primary])
    );

    // 2. 兼容历史 lyrics_position -> 套用默认尺寸并保持可见
    let from_legacy =
        resolve_lyrics_window_bounds(None, Some(WindowPosition { x: 400, y: 700 }), &[primary]);
    assert_eq!(
        from_legacy,
        WindowBounds {
            x: 400,
            y: 700,
            width: LYRICS_DEFAULT_WIDTH,
            height: LYRICS_DEFAULT_HEIGHT,
        }
    );

    // 3. 保存了越界尺寸与副屏坐标 -> 尺寸夹紧，双屏在时保留在副屏
    let saved = WindowBounds {
        x: 2400,
        y: 800,
        width: 2200,
        height: 40,
    };
    let dual = resolve_lyrics_window_bounds(Some(saved), None, &[primary, secondary]);
    assert_eq!(dual.width, LYRICS_MAX_WIDTH);
    assert_eq!(dual.height, LYRICS_MIN_HEIGHT);
    assert!(dual.x >= secondary.x && dual.x + dual.width as i32 <= secondary.x + 1920);

    // 4. 副屏断开后自动回退到主屏可视区
    let single = resolve_lyrics_window_bounds(Some(saved), None, &[primary]);
    assert_eq!(single.width, LYRICS_MAX_WIDTH);
    assert_eq!(single.height, LYRICS_MIN_HEIGHT);
    assert!(single.x >= primary.x && single.x + single.width as i32 <= 1920);
    assert!(single.y >= primary.y && single.y + single.height as i32 <= 1080);
}

#[test]
fn resolve_close_action_respects_all_four_policies_and_browser_audio_guard() {
    // 1. 显式退出或关闭托盘驻留时始终直接允许关闭
    let mut prefs = DesktopPrefs {
        close_to_tray: false,
        window_memory_policy: DesktopWindowMemoryPolicy::DestroyOnClose,
        ..DesktopPrefs::default()
    };
    assert_eq!(
        resolve_close_action(&prefs, false, false),
        CloseWindowAction::AllowClose
    );
    prefs.close_to_tray = true;
    assert_eq!(
        resolve_close_action(&prefs, true, false),
        CloseWindowAction::AllowClose
    );

    // 2. 常驻秒开：仅隐藏
    prefs.window_memory_policy = DesktopWindowMemoryPolicy::HideToTray;
    assert_eq!(
        resolve_close_action(&prefs, false, false),
        CloseWindowAction::HideOnly
    );

    // 3. 闲置自动释放：隐藏并武装合法范围的倒计时
    prefs.window_memory_policy = DesktopWindowMemoryPolicy::IdleDestroyWebview;
    prefs.idle_destroy_minutes = 30;
    assert_eq!(
        resolve_close_action(&prefs, false, false),
        CloseWindowAction::HideAndArmIdleDestroy { delay_minutes: 30 }
    );
    prefs.idle_destroy_minutes = 0;
    assert_eq!(
        resolve_close_action(&prefs, false, false),
        CloseWindowAction::HideAndArmIdleDestroy { delay_minutes: 1 }
    );

    // 4. 关闭即释放：浏览器音频未播放时立即销毁；正在播放时保护性降级为隐藏
    prefs.window_memory_policy = DesktopWindowMemoryPolicy::DestroyOnClose;
    assert_eq!(
        resolve_close_action(&prefs, false, false),
        CloseWindowAction::DestroyImmediately
    );
    assert_eq!(
        resolve_close_action(&prefs, false, true),
        CloseWindowAction::FallbackHideForBrowserAudio
    );

    // 5. 纯 WebUI 托盘模式：同样受浏览器音频保护
    prefs.window_memory_policy = DesktopWindowMemoryPolicy::WebuiTrayOnly;
    assert_eq!(
        resolve_close_action(&prefs, false, false),
        CloseWindowAction::DestroyImmediately
    );
    assert_eq!(
        resolve_close_action(&prefs, false, true),
        CloseWindowAction::FallbackHideForBrowserAudio
    );
}

#[test]
fn idle_timeout_and_zero_window_keep_alive_guards_behave_safely() {
    assert!(should_destroy_on_idle_timeout(
        DesktopWindowMemoryPolicy::IdleDestroyWebview,
        false,
        false,
        false,
    ));
    // 窗口重新可见、正在退出、策略已变或浏览器音频播放中均不得销毁
    assert!(!should_destroy_on_idle_timeout(
        DesktopWindowMemoryPolicy::IdleDestroyWebview,
        false,
        true,
        false,
    ));
    assert!(!should_destroy_on_idle_timeout(
        DesktopWindowMemoryPolicy::IdleDestroyWebview,
        false,
        false,
        true,
    ));
    assert!(!should_destroy_on_idle_timeout(
        DesktopWindowMemoryPolicy::HideToTray,
        false,
        false,
        false,
    ));
    assert!(!should_destroy_on_idle_timeout(
        DesktopWindowMemoryPolicy::IdleDestroyWebview,
        true,
        false,
        false,
    ));

    // 零窗口进程保活判定
    let mut prefs = DesktopPrefs::default();
    assert!(!should_keep_process_alive_on_zero_windows(&prefs, false));

    prefs.window_memory_policy = DesktopWindowMemoryPolicy::DestroyOnClose;
    assert!(should_keep_process_alive_on_zero_windows(&prefs, false));
    assert!(!should_keep_process_alive_on_zero_windows(&prefs, true));

    prefs.close_to_tray = false;
    assert!(!should_keep_process_alive_on_zero_windows(&prefs, false));

    // 纯 WebUI 模式即使 close_to_tray 为 false 也应保活后台托盘，直到显式退出
    prefs.window_memory_policy = DesktopWindowMemoryPolicy::WebuiTrayOnly;
    assert!(should_keep_process_alive_on_zero_windows(&prefs, false));
    assert!(!should_keep_process_alive_on_zero_windows(&prefs, true));
}

#[test]
fn idle_destroy_timer_supports_fire_cancel_and_rearm_without_stale_callbacks() {
    let timer = IdleDestroyTimer::new();
    let fired = Arc::new(AtomicUsize::new(0));

    // 1. 提前取消后不应触发回调
    let fired_cancel = Arc::clone(&fired);
    timer.arm(Duration::from_millis(60), move || {
        fired_cancel.fetch_add(1, Ordering::SeqCst);
    });
    assert!(timer.is_pending());
    assert!(timer.cancel());
    assert!(!timer.is_pending());
    std::thread::sleep(Duration::from_millis(90));
    assert_eq!(fired.load(Ordering::SeqCst), 0);

    // 2. 连续武装两次，仅最新一代回调生效（旧代际自动作废）
    let fired_stale = Arc::clone(&fired);
    timer.arm(Duration::from_millis(25), move || {
        fired_stale.fetch_add(10, Ordering::SeqCst);
    });
    let fired_fresh = Arc::clone(&fired);
    timer.arm(Duration::from_millis(45), move || {
        fired_fresh.fetch_add(1, Ordering::SeqCst);
    });
    std::thread::sleep(Duration::from_millis(120));
    assert_eq!(fired.load(Ordering::SeqCst), 1);
    assert!(!timer.is_pending());
}

#[test]
fn resolve_headless_media_endpoint_maps_all_actions_and_remote_auth() {
    let local_prefs = DesktopPrefs::default();
    let cases = [
        (DesktopMediaAction::PlayPause, "/api/player/toggle"),
        (DesktopMediaAction::Play, "/api/player/play"),
        (DesktopMediaAction::Pause, "/api/player/pause"),
        (DesktopMediaAction::Stop, "/api/player/stop"),
        (DesktopMediaAction::Next, "/api/player/next"),
        (DesktopMediaAction::Previous, "/api/player/prev"),
    ];
    for (action, suffix) in cases {
        let (url, token) =
            resolve_headless_media_endpoint(&local_prefs, "http://127.0.0.1:38123", action);
        assert_eq!(url, format!("http://127.0.0.1:38123{suffix}"));
        assert!(token.is_none());
    }

    let remote_prefs = DesktopPrefs {
        connection_mode: ConnectionMode::Remote,
        active_profile_id: Some("srv-home".to_string()),
        remote_profiles: vec![RemoteServerProfile {
            id: "srv-home".to_string(),
            name: "Home".to_string(),
            base_url: "https://melo.home.lan/".to_string(),
            token: "bearer-xyz".to_string(),
            ..RemoteServerProfile::default()
        }],
        ..DesktopPrefs::default()
    };
    let (url, token) = resolve_headless_media_endpoint(
        &remote_prefs,
        "http://127.0.0.1:38123",
        DesktopMediaAction::Next,
    );
    assert_eq!(url, "https://melo.home.lan/api/player/next");
    assert_eq!(token.as_deref(), Some("bearer-xyz"));
}

#[test]
fn mini_right_edge_dock_detection_and_peek_coordinates_respect_dpi_and_multimonitor() {
    // 2x Retina 主屏（物理 2880x1800）
    let retina = MonitorRect {
        x: 0,
        y: 0,
        width: 2880,
        height: 1800,
    };
    let full_w = scale_logical_px(MINI_WIDTH, 2.0);
    let peek_w = scale_logical_px(MINI_PEEK_WIDTH, 2.0);
    let mini_h = scale_logical_px(MINI_HEIGHT, 2.0);
    let threshold = scale_logical_px(EDGE_SNAP_THRESHOLD as u32, 2.0) as i32;
    assert_eq!(full_w, 680);
    assert_eq!(peek_w, 36);
    assert_eq!(mini_h, 136);
    assert_eq!(threshold, 36);

    // 贴齐右边缘（x = 2880 - 680 = 2200）及阈值内均判定为右停靠
    assert!(is_docked_to_right_edge(
        WindowPosition { x: 2200, y: 400 },
        full_w,
        retina,
        threshold,
    ));
    assert!(is_docked_to_right_edge(
        WindowPosition { x: 2170, y: 400 },
        full_w,
        retina,
        threshold,
    ));
    // 远离右边缘不触发右停靠
    assert!(!is_docked_to_right_edge(
        WindowPosition { x: 1800, y: 400 },
        full_w,
        retina,
        threshold,
    ));

    // 收起态窄条紧贴显示器右边界，不向相邻副屏溢出
    let peek_pos = compute_right_edge_docked_position(400, peek_w, mini_h, retina);
    assert_eq!(peek_pos, WindowPosition { x: 2844, y: 400 });

    // 滑出展开后右边缘保持对齐
    let revealed_pos = compute_right_edge_docked_position(400, full_w, mini_h, retina);
    assert_eq!(revealed_pos, WindowPosition { x: 2200, y: 400 });

    // 纵坐标越界时安全夹紧到显示器范围内
    let clamped_bottom = compute_right_edge_docked_position(2000, peek_w, mini_h, retina);
    assert_eq!(
        clamped_bottom,
        WindowPosition {
            x: 2844,
            y: 1800 - mini_h as i32,
        }
    );

    // 右侧副屏（x = 1920, width = 2560）同样正确贴齐自身右边缘
    let secondary = MonitorRect {
        x: 1920,
        y: 0,
        width: 2560,
        height: 1440,
    };
    let sec_peek = compute_right_edge_docked_position(300, MINI_PEEK_WIDTH, MINI_HEIGHT, secondary);
    assert_eq!(
        sec_peek,
        WindowPosition {
            x: 1920 + 2560 - MINI_PEEK_WIDTH as i32,
            y: 300,
        }
    );

    // 历史 desktop.json 若误存 2x 物理尺寸（如 3420×2148），在 2x Retina 上自动回落默认逻辑尺寸而非撑爆屏幕
    assert_eq!(
        sanitize_main_window_logical_size(3420, 2148, &[retina], 2.0),
        (MAIN_DEFAULT_WIDTH, MAIN_DEFAULT_HEIGHT)
    );
    // 合法逻辑尺寸原样保留
    assert_eq!(
        sanitize_main_window_logical_size(1280, 820, &[retina], 2.0),
        (1280, 820)
    );
}
