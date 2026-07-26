/// TUI 中可触发的动作。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    TogglePlayback,
    Next,
    Prev,
    Quit,
    OpenSearch,
    OpenHelp,
    LoadSelectedPlaylistPreview,
    PlaySelectedPlaylistFromStart,
    PlaySelectedPreviewSong,
    CycleRepeatMode,
    ToggleShuffle,
    /// 切换到指定视图（1-based 数字键语义）。
    SelectView(u8),
    /// 提交当前搜索框内容。
    SubmitSearch,
}

/// TUI 的稳定动作标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActionId {
    FocusNext,
    FocusPrev,
    MoveUp,
    MoveDown,
    JumpTop,
    JumpBottom,
    PageUp,
    PageDown,
    Activate,
    PlaySelection,
    PlayPreviewSelection,
    LoadPreview,
    TogglePlayback,
    Next,
    Prev,
    CycleRepeatMode,
    ToggleShuffle,
    OpenHelp,
    Quit,
    /// 打开 Search 视图并聚焦输入框。
    OpenSearch,
    /// 提交 Search 查询。
    SubmitSearch,
    /// 切换到第 N 个视图（1-based，对应数字键）。
    SelectView(u8),
}

/// 键盘与鼠标统一归一化后的交互意图。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Intent {
    Action(ActionId),
    SelectPlaylist { index: usize, focus: bool },
    SelectPreview { index: usize, focus: bool },
    ScrollPreview(isize),
    ScrollPlaylist(isize),
}
