//! 桌面壳向前端推送的强类型 Tauri Events（经 `tauri-specta` 自动生成 TypeScript 绑定）。

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri_specta::Event;

/// 系统托盘、全局媒体键与 OS 媒体控制统一映射后的播控动作。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum DesktopMediaAction {
    PlayPause,
    Play,
    Pause,
    Next,
    Previous,
    Stop,
}

/// 桌面端播控事件（来源：系统托盘菜单 / 全局媒体快捷键 / OS 媒体控制中心 / 桌面歌词窗）。
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
pub struct DesktopMediaActionEvent {
    /// 目标播控动作。
    pub action: DesktopMediaAction,
}

/// 拖拽本地音频文件或文件夹到桌面主窗口时推送的路径事件。
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
pub struct DesktopFilesDroppedEvent {
    /// 用户拖入窗口的本地绝对路径列表。
    pub paths: Vec<String>,
}

/// 主窗口 ↔ 迷你胶囊模式切换事件（驱动单 WebView 原地切换 `<MiniPlayer />` 与主界面）。
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
pub struct DesktopWindowModeEvent {
    /// 当前是否处于迷你胶囊模式。
    pub mini_mode: bool,
    /// 迷你模式下当前是否展开播放列表。
    pub playlist_expanded: bool,
    /// 迷你胶囊当前是否贴靠屏幕右边缘（满足自动隐藏条件）。
    #[serde(default)]
    pub mini_docked_right: bool,
    /// 迷你胶囊当前是否已收起至右边缘窄条露出态。
    #[serde(default)]
    pub mini_edge_hidden: bool,
}

/// 独立桌面悬浮歌词的逐字/逐词时间切片（时间单位：秒）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Type)]
pub struct DesktopLyricWord {
    /// 当前字/词起始播放秒数。
    pub start_seconds: f64,
    /// 当前字/词结束播放秒数。
    pub end_seconds: f64,
    /// 当前字/词文本。
    pub text: String,
}

/// 独立桌面悬浮歌词窗口的实时歌词快照同步事件。
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
pub struct DesktopLyricsSyncEvent {
    /// 当前曲目标题。
    pub title: Option<String>,
    /// 当前艺人名。
    pub artist: Option<String>,
    /// 主高亮歌词行。
    pub primary_line: String,
    /// 下一句预览行（双行模式用）。
    pub secondary_line: Option<String>,
    /// 是否命中时间轴同步歌词。
    pub synced: bool,
    /// 是否播放中。
    pub is_playing: bool,
    /// 可选歌词专用字体族名（系统字体或动态注册的自定义字体族名）。
    #[serde(default)]
    pub lyrics_font_family: Option<String>,
    /// 可选服务端自定义字体 ID（用于在独立桌面歌词 WebView 内拉取并注册 `FontFace`）。
    #[serde(default)]
    #[specta(type = Option<specta_typescript::Number>)]
    pub lyrics_font_id: Option<i64>,
    /// 可选歌词字重（`400` / `500` / `600`）。
    #[serde(default)]
    pub lyrics_font_weight: Option<u16>,
    /// 快照发射时刻的精确播放秒数（供独立窗 60fps 本地时钟插值作为锚点）。
    #[serde(default)]
    pub position_seconds: f64,
    /// 当前激活歌词行起始秒数。
    #[serde(default)]
    pub line_start_seconds: Option<f64>,
    /// 当前激活歌词行结束秒数。
    #[serde(default)]
    pub line_end_seconds: Option<f64>,
    /// 当前激活歌词行的双语翻译副行文本。
    #[serde(default)]
    pub translated_line: Option<String>,
    /// 当前激活歌词行的逐字/逐词时间切片列表。
    #[serde(default)]
    pub words: Vec<DesktopLyricWord>,
}

/// 独立桌面悬浮歌词窗口的鼠标穿透锁定状态变化事件（主窗/托盘/歌词窗三端同步）。
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
pub struct DesktopLyricsLockEvent {
    /// `true` 表示开启鼠标穿透锁定；`false` 表示解锁可拖拽调节。
    pub locked: bool,
}

/// 独立桌面悬浮歌词窗口的开关与穿透锁定统一状态同步事件（主窗/托盘/歌词窗三端同步）。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Type, Event)]
pub struct DesktopLyricsStateEvent {
    /// 独立桌面悬浮歌词窗口当前是否已打开。
    pub open: bool,
    /// 独立桌面悬浮歌词窗口当前是否处于鼠标穿透锁定态。
    pub locked: bool,
}

/// 托盘二级菜单及窗口生命周期护栏触发的运维/导航动作。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum DesktopTrayAction {
    /// 触发一次桌面端更新检查并反馈结果。
    CheckUpdate,
    /// 打开系统设置页（用于排查连接或管理远端档案）。
    OpenSettings,
    /// 浏览器 `<audio>` 正在播放时触发销毁主 WebView 被自动降级为仅隐藏窗口的通知。
    BrowserAudioProtectedHide,
}

/// 系统托盘菜单发往前端的运维动作事件。
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
pub struct DesktopTrayActionEvent {
    /// 目标托盘动作。
    pub action: DesktopTrayAction,
}

pub use crate::native_player::DesktopPlaybackStateEvent;
