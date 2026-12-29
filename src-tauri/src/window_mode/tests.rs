use crate::config::WindowPosition;

use super::{
    EDGE_SNAP_THRESHOLD, MINI_HEIGHT, MINI_WIDTH, MonitorRect, clamp_position_to_monitors,
    snap_position_to_edges,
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
