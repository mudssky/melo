//! `iocraft` TUI 遥控器启动入口（自动识别非 TTY 管道模式，绝不强行接管终端）。

use std::io::{self, IsTerminal};

use iocraft::prelude::*;

use crate::core::error::{MeloError, MeloResult};
use crate::tui::app::RemoteApp;
use crate::tui::client::TuiClient;
use crate::tui::state::RemoteTuiState;

/// TUI 启动上下文参数。
#[derive(Debug, Clone, Default)]
pub struct LaunchContext {
    /// 启动时所在目录提示。
    pub launch_cwd: Option<String>,
    /// 打开来源标签（如目录或歌单名）。
    pub source_label: Option<String>,
    /// 启动期状态提示。
    pub startup_notice: Option<String>,
    /// 是否显示底部快捷键提示。
    pub footer_hints_enabled: bool,
}

/// 启动极简 `iocraft` TUI 遥控器；若标准输入/输出不是 TTY，则输出紧凑纯文本摘要并干净退出。
///
/// # 参数
/// - `base_url`：daemon HTTP 基础地址
/// - `launch`：启动上下文配置
///
/// # 返回值
/// - `MeloResult<()>`：正常退出返回 `Ok(())`
pub async fn start(base_url: String, launch: LaunchContext) -> MeloResult<()> {
    // 非 TTY / 管道场景：严禁强行切换 alternate screen，直接打印当前状态摘要返回
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        let client = TuiClient::new(base_url);
        let mut summary_state = RemoteTuiState::default();
        if let Ok(snap) = client.next_snapshot().await {
            summary_state.player = snap.player;
        }
        if let Ok(audio) = client.audio_status().await {
            summary_state.audio = audio;
        }
        println!("{}", summary_state.render_plain_summary());
        return Ok(());
    }

    let initial_notice = launch
        .startup_notice
        .or_else(|| launch.source_label.map(|label| format!("来源: {label}")))
        .or_else(|| launch.launch_cwd.map(|cwd| format!("目录: {cwd}")));

    element! {
        RemoteApp(
            base_url: base_url,
            initial_notice: initial_notice,
            show_footer_hints: launch.footer_hints_enabled,
        )
    }
    .fullscreen()
    .await
    .map_err(|err| MeloError::Message(format!("iocraft_tui_failed: {err}")))
}
