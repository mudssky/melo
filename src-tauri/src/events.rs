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

/// 桌面端播控事件（来源：系统托盘菜单 / 全局媒体快捷键 / OS 媒体控制中心）。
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
