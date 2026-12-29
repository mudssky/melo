//! 基于 `iocraft 0.9` 的极简声明式 TUI 遥控器。
//!
//! 定位：专注高频终端遥控（正在播放 + 音频规格徽标 + 同步歌词 + 队列 + 模糊搜歌切歌），
//! 复杂曲库管理、内嵌标签编辑与插件设置统一交给桌面端/WebUI。

pub mod app;
pub mod client;
pub mod run;
pub mod state;

#[cfg(test)]
mod tests;
