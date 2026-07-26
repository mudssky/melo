use std::collections::BTreeMap;
use std::time::Duration;

use ratatui::layout::Rect;
use ratatui::widgets::ListState;

use crate::core::model::player::PlayerSnapshot;
use crate::tui::event::Action;

/// TUI 当前视图（与 `ViewKind` 同义，保留旧名兼容）。
pub type ActiveView = crate::tui::view::ViewKind;

/// 重新导出视图枚举，便于调用方使用。
pub use crate::tui::view::ViewKind;

/// TUI 当前焦点区域。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusArea {
    /// 歌单列表（Playlists 视图）。
    PlaylistList,
    /// 歌单预览（Playlists 视图）。
    PlaylistPreview,
    /// 当前视图主列表（Songs/Queue/Settings/Search 结果等）。
    ViewPrimary,
    /// 联动副列表（Artists/Albums 歌曲）。
    ViewSecondary,
    /// Search 输入框。
    SearchInput,
}

/// 歌单预览区域的歌曲行。
pub struct PreviewSongRow {
    /// 预览歌曲 ID。
    pub song_id: i64,
    /// 预览歌曲标题。
    pub title: String,
}

/// 等待 runtime 确认的歌单切歌请求。
pub struct PendingPlaylistPlay {
    /// 目标来源名。
    pub source_name: String,
    /// 目标歌曲 ID。
    pub target_song_id: i64,
    /// 目标来源内索引。
    pub target_index: usize,
}

/// TUI 应用状态。
pub struct App {
    /// 当前播放器快照。
    pub player: PlayerSnapshot,
    /// 当前轻量播放运行时快照。
    pub runtime: crate::core::model::playback_runtime::PlaybackRuntimeSnapshot,
    /// 当前活动运行时任务。
    pub active_task: Option<crate::core::model::runtime_task::RuntimeTaskSnapshot>,
    /// 当前激活视图。
    pub active_view: ActiveView,
    /// 当前焦点区域。
    pub focus: FocusArea,
    /// Songs 视图状态。
    pub songs_state: crate::tui::view::SongsState,
    /// Search 视图状态。
    pub search_state: crate::tui::view::SearchState,
    /// Artists 视图状态。
    pub artists_state: crate::tui::view::ArtistsState,
    /// Albums 视图状态。
    pub albums_state: crate::tui::view::AlbumsState,
    /// Queue 视图选择状态。
    pub queue_state: crate::tui::view::QueueState,
    /// Settings 视图状态。
    pub settings_state: crate::tui::view::SettingsState,
    /// 调用方 shell 的当前目录。
    pub launch_cwd: Option<String>,
    /// 启动来源标签。
    pub source_label: Option<String>,
    /// 启动阶段要展示的一次性提示。
    pub startup_notice: Option<String>,
    /// 是否显示底部快捷键提示。
    pub footer_hints_enabled: bool,
    /// 当前是否打开帮助弹层。
    pub show_help: bool,
    /// 当前歌单浏览快照。
    pub playlist_browser: crate::core::model::tui::PlaylistBrowserSnapshot,
    /// 左侧来源列表视口状态。
    pub source_viewport: crate::tui::viewports::ViewportState,
    /// 中部曲目列表视口状态。
    pub track_viewport: crate::tui::viewports::ViewportState,
    /// 歌词列表视口状态。
    pub lyric_viewport: crate::tui::viewports::ViewportState,
    /// 歌词自动跟随状态。
    pub lyric_follow_state: crate::tui::lyrics::LyricFollowState,
    /// 本地播放时间锚点。
    pub playback_clock: crate::tui::playback_clock::PlaybackClock,
    /// 左侧歌单列表的状态。
    pub playlist_state: ListState,
    /// 右侧预览列表的状态。
    pub preview_state: ListState,
    /// 当前选中的歌单名。
    pub selected_playlist_name: Option<String>,
    /// 当前预览对应的歌单名。
    pub preview_name: Option<String>,
    /// 当前歌单预览完整行模型。
    pub preview_songs: Vec<PreviewSongRow>,
    /// 当前歌单预览标题列表。
    pub preview_titles: Vec<String>,
    /// 当前选中的预览索引。
    pub selected_preview_index: usize,
    /// 当前是否正在加载预览。
    pub preview_loading: bool,
    /// 当前预览错误。
    pub preview_error: Option<String>,
    /// 当前队列标题列表。
    pub queue_titles: Vec<String>,
    /// 当前播放曲目的歌曲 ID。
    pub current_track_song_id: Option<i64>,
    /// 当前播放曲目的歌词文本。
    pub current_track_lyrics: Option<String>,
    /// 当前播放曲目的封面摘要。
    pub current_track_cover_summary: Option<String>,
    /// 终端封面协议探测结果。
    pub cover_protocol: crate::tui::cover::CoverProtocol,
    /// 进程内封面栅格缓存。
    pub cover_cache: crate::tui::cover::CoverCache,
    /// 曲目低频内容缓存。
    pub track_content_cache: BTreeMap<i64, crate::core::model::track_content::TrackContentSnapshot>,
    /// 当前等待远端确认的运行时动作。
    pending_runtime_action: Option<crate::tui::event::ActionId>,
    /// 当前等待 runtime 确认的歌单切歌请求。
    pending_playlist_play: Option<PendingPlaylistPlay>,
    /// 当前是否需要根据最新 count 重拉预览。
    preview_reload_needed: bool,
}

impl App {
    /// 创建测试用 TUI 状态。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Self`：测试用 app 状态
    pub fn new_for_test() -> Self {
        Self {
            player: PlayerSnapshot::default(),
            runtime: crate::core::model::playback_runtime::PlaybackRuntimeSnapshot {
                generation: 0,
                playback_state: "idle".to_string(),
                current_source_ref: None,
                current_song_id: None,
                current_index: None,
                position_seconds: None,
                duration_seconds: None,
                playback_mode: crate::core::model::playback_mode::PlaybackMode::Ordered,
                volume_percent: 100,
                muted: false,
                last_error_code: None,
            },
            active_task: None,
            active_view: ActiveView::Playlists,
            focus: FocusArea::PlaylistList,
            songs_state: crate::tui::view::SongsState::default(),
            search_state: crate::tui::view::SearchState::default(),
            artists_state: crate::tui::view::ArtistsState::default(),
            albums_state: crate::tui::view::AlbumsState::default(),
            queue_state: crate::tui::view::QueueState::default(),
            settings_state: crate::tui::view::SettingsState::default(),
            launch_cwd: None,
            source_label: None,
            startup_notice: None,
            footer_hints_enabled: true,
            show_help: false,
            playlist_browser: crate::core::model::tui::PlaylistBrowserSnapshot::default(),
            source_viewport: crate::tui::viewports::ViewportState::new(1),
            track_viewport: crate::tui::viewports::ViewportState::new(1),
            lyric_viewport: crate::tui::viewports::ViewportState::new(1),
            lyric_follow_state: crate::tui::lyrics::LyricFollowState::new(Duration::from_secs(3)),
            playback_clock: crate::tui::playback_clock::PlaybackClock::default(),
            playlist_state: ListState::default(),
            preview_state: ListState::default(),
            selected_playlist_name: None,
            preview_name: None,
            preview_songs: Vec::new(),
            preview_titles: Vec::new(),
            selected_preview_index: 0,
            preview_loading: false,
            preview_error: None,
            queue_titles: Vec::new(),
            current_track_song_id: None,
            current_track_lyrics: None,
            current_track_cover_summary: None,
            cover_protocol: crate::tui::cover::CoverProtocol::Unsupported,
            cover_cache: crate::tui::cover::CoverCache::new(16),
            track_content_cache: BTreeMap::new(),
            pending_runtime_action: None,
            pending_playlist_play: None,
            preview_reload_needed: false,
        }
    }

    /// 处理键盘事件并映射到动作。
    ///
    /// # 参数
    /// - `key`：键盘事件
    ///
    /// # 返回值
    /// - `Option<Action>`：命中的动作
    pub fn handle_key(&mut self, key: crossterm::event::KeyEvent) -> Option<Action> {
        // Search 输入焦点下优先吃字符，避免与全局快捷键冲突。
        if self.focus == FocusArea::SearchInput
            && self.active_view == ActiveView::Search
            && !self.show_help
        {
            match key.code {
                crossterm::event::KeyCode::Char(ch)
                    if !key
                        .modifiers
                        .contains(crossterm::event::KeyModifiers::CONTROL) =>
                {
                    if ch == '/' && self.search_state.query.is_empty() {
                        return Some(Action::OpenSearch);
                    }
                    self.search_state.push_char(ch);
                    return None;
                }
                crossterm::event::KeyCode::Backspace => {
                    self.search_state.backspace();
                    return None;
                }
                crossterm::event::KeyCode::Enter => return Some(Action::SubmitSearch),
                crossterm::event::KeyCode::Esc => {
                    self.focus = FocusArea::ViewPrimary;
                    return None;
                }
                crossterm::event::KeyCode::Tab => {
                    self.cycle_focus_forward();
                    return None;
                }
                _ => {}
            }
        }

        match key.code {
            crossterm::event::KeyCode::Up => self.handle_up_key(),
            crossterm::event::KeyCode::Down => self.handle_down_key(),
            crossterm::event::KeyCode::Tab => {
                self.cycle_focus_forward();
                None
            }
            crossterm::event::KeyCode::Enter => self.handle_enter_key(),
            crossterm::event::KeyCode::Char(' ') => Some(Action::TogglePlayback),
            crossterm::event::KeyCode::Char('>') => Some(Action::Next),
            crossterm::event::KeyCode::Char('<') => Some(Action::Prev),
            crossterm::event::KeyCode::Char('/') => {
                self.select_view(ActiveView::Search);
                Some(Action::OpenSearch)
            }
            crossterm::event::KeyCode::Char('r') => Some(Action::CycleRepeatMode),
            crossterm::event::KeyCode::Char('s') => Some(Action::ToggleShuffle),
            crossterm::event::KeyCode::Char(digit @ '1'..='8') => {
                let n = digit.to_digit(10).unwrap_or(0) as u8;
                if let Some(view) = ActiveView::from_digit(n) {
                    self.select_view(view);
                    Some(Action::SelectView(n))
                } else {
                    None
                }
            }
            crossterm::event::KeyCode::Char('?') => {
                self.show_help = !self.show_help;
                if self.show_help {
                    self.active_view = ActiveView::Help;
                }
                Some(Action::OpenHelp)
            }
            crossterm::event::KeyCode::Esc => {
                if self.show_help {
                    self.show_help = false;
                    if self.active_view == ActiveView::Help {
                        self.select_view(ActiveView::Playlists);
                    }
                    None
                } else {
                    None
                }
            }
            crossterm::event::KeyCode::Char('q') => {
                if self.show_help {
                    self.show_help = false;
                    None
                } else {
                    Some(Action::Quit)
                }
            }
            _ => None,
        }
    }

    /// 根据稳定动作 ID 处理本地状态变更。
    ///
    /// # 参数
    /// - `action`：要处理的动作 ID
    ///
    /// # 返回值
    /// - `Option<crate::tui::event::Intent>`：如需进一步执行副作用则返回意图
    pub fn handle_action(
        &mut self,
        action: crate::tui::event::ActionId,
    ) -> Option<crate::tui::event::Intent> {
        match action {
            crate::tui::event::ActionId::FocusNext => {
                self.cycle_focus_forward();
                None
            }
            crate::tui::event::ActionId::FocusPrev => {
                if self.show_help {
                    self.show_help = false;
                    if self.active_view == ActiveView::Help {
                        self.select_view(ActiveView::Playlists);
                    }
                } else {
                    self.cycle_focus_backward();
                }
                None
            }
            crate::tui::event::ActionId::OpenSearch => {
                self.select_view(ActiveView::Search);
                None
            }
            crate::tui::event::ActionId::SelectView(n) => {
                if let Some(view) = ActiveView::from_digit(n) {
                    self.select_view(view);
                }
                None
            }
            crate::tui::event::ActionId::SubmitSearch => Some(crate::tui::event::Intent::Action(
                crate::tui::event::ActionId::SubmitSearch,
            )),
            crate::tui::event::ActionId::Activate => match (self.active_view, self.focus) {
                (ActiveView::Playlists, FocusArea::PlaylistList) => Some(
                    crate::tui::event::Intent::Action(crate::tui::event::ActionId::PlaySelection),
                ),
                (ActiveView::Playlists, FocusArea::PlaylistPreview) => {
                    Some(crate::tui::event::Intent::Action(
                        crate::tui::event::ActionId::PlayPreviewSelection,
                    ))
                }
                (ActiveView::Search, FocusArea::SearchInput) => Some(
                    crate::tui::event::Intent::Action(crate::tui::event::ActionId::SubmitSearch),
                ),
                // 其余视图的 Activate 由 run 层 activate_current_view_item 处理。
                _ => None,
            },
            _ => None,
        }
    }

    /// 处理向上移动键。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Option<Action>`：是否需要触发新动作
    fn handle_up_key(&mut self) -> Option<Action> {
        self.navigate_current_list(-1)
    }

    /// 处理向下移动键。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Option<Action>`：是否需要触发新动作
    fn handle_down_key(&mut self) -> Option<Action> {
        self.navigate_current_list(1)
    }

    /// 处理 Enter：按当前视图/焦点分发动作。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Option<Action>`：需要副作用时返回动作
    fn handle_enter_key(&mut self) -> Option<Action> {
        match (self.active_view, self.focus) {
            (ActiveView::Playlists, FocusArea::PlaylistList) => {
                Some(Action::PlaySelectedPlaylistFromStart)
            }
            (ActiveView::Playlists, FocusArea::PlaylistPreview) => {
                Some(Action::PlaySelectedPreviewSong)
            }
            (ActiveView::Search, FocusArea::SearchInput) => Some(Action::SubmitSearch),
            _ => None,
        }
    }

    /// 按偏移量移动歌单选择。
    ///
    /// # 参数
    /// - `delta`：移动偏移，负数表示向上，正数表示向下
    ///
    /// # 返回值
    /// - `Option<Action>`：选择发生变化时返回加载预览动作
    fn move_selected_playlist(&mut self, delta: isize) -> Option<Action> {
        if self.playlist_browser.visible_playlists.is_empty() {
            return None;
        }

        let current_index = self
            .selected_playlist_name
            .as_ref()
            .and_then(|selected| {
                self.playlist_browser
                    .visible_playlists
                    .iter()
                    .position(|playlist| &playlist.name == selected)
            })
            .unwrap_or(0);
        let next_index = if delta.is_negative() {
            current_index.saturating_sub(delta.unsigned_abs())
        } else {
            (current_index + delta as usize).min(
                self.playlist_browser
                    .visible_playlists
                    .len()
                    .saturating_sub(1),
            )
        };
        match self.select_playlist_index(next_index) {
            Some(crate::tui::event::Intent::Action(crate::tui::event::ActionId::LoadPreview)) => {
                Some(Action::LoadSelectedPlaylistPreview)
            }
            _ => None,
        }
    }

    /// 切换到目标视图并设置默认焦点。
    ///
    /// # 参数
    /// - `view`：目标视图
    ///
    /// # 返回值
    /// - 无
    pub fn select_view(&mut self, view: ActiveView) {
        self.active_view = view;
        self.show_help = matches!(view, ActiveView::Help);
        self.focus = match view {
            ActiveView::Playlists => FocusArea::PlaylistList,
            ActiveView::Search => FocusArea::SearchInput,
            ActiveView::Help => FocusArea::ViewPrimary,
            ActiveView::Artists | ActiveView::Albums => FocusArea::ViewPrimary,
            ActiveView::Songs | ActiveView::Queue | ActiveView::Settings => FocusArea::ViewPrimary,
        };
        if matches!(view, ActiveView::Queue) {
            self.queue_state.clamp_to_len(self.queue_titles.len());
        }
    }

    /// 向前循环当前视图内焦点。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - 无
    pub fn cycle_focus_forward(&mut self) {
        self.focus = match self.active_view {
            ActiveView::Playlists => match self.focus {
                FocusArea::PlaylistList => FocusArea::PlaylistPreview,
                _ => FocusArea::PlaylistList,
            },
            ActiveView::Search => match self.focus {
                FocusArea::SearchInput => FocusArea::ViewPrimary,
                _ => FocusArea::SearchInput,
            },
            ActiveView::Artists | ActiveView::Albums => match self.focus {
                FocusArea::ViewPrimary => FocusArea::ViewSecondary,
                _ => FocusArea::ViewPrimary,
            },
            _ => FocusArea::ViewPrimary,
        };
    }

    /// 向后循环当前视图内焦点。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - 无
    pub fn cycle_focus_backward(&mut self) {
        self.focus = match self.active_view {
            ActiveView::Playlists => match self.focus {
                FocusArea::PlaylistPreview => FocusArea::PlaylistList,
                _ => FocusArea::PlaylistPreview,
            },
            ActiveView::Search => match self.focus {
                FocusArea::ViewPrimary => FocusArea::SearchInput,
                _ => FocusArea::ViewPrimary,
            },
            ActiveView::Artists | ActiveView::Albums => match self.focus {
                FocusArea::ViewSecondary => FocusArea::ViewPrimary,
                _ => FocusArea::ViewSecondary,
            },
            _ => FocusArea::ViewPrimary,
        };
    }

    /// 按当前视图与焦点移动列表选择。
    ///
    /// # 参数
    /// - `delta`：偏移量
    ///
    /// # 返回值
    /// - `Option<Action>`：Playlists 列表变化时可能返回预览加载
    pub fn navigate_current_list(&mut self, delta: isize) -> Option<Action> {
        match (self.active_view, self.focus) {
            (ActiveView::Playlists, FocusArea::PlaylistList) => self.move_selected_playlist(delta),
            (ActiveView::Playlists, FocusArea::PlaylistPreview) => {
                if self.preview_titles.is_empty() {
                    return None;
                }
                let next = if delta.is_negative() {
                    self.selected_preview_index
                        .saturating_sub(delta.unsigned_abs())
                } else {
                    (self.selected_preview_index + delta as usize)
                        .min(self.preview_titles.len() - 1)
                };
                self.selected_preview_index = next;
                self.preview_state.select(Some(next));
                None
            }
            (ActiveView::Songs, FocusArea::ViewPrimary) => {
                self.songs_state.move_selection(delta);
                None
            }
            (ActiveView::Search, FocusArea::ViewPrimary) => {
                self.search_state.move_selection(delta);
                None
            }
            (ActiveView::Artists, FocusArea::ViewPrimary) => {
                let _ = self.artists_state.move_selection(delta);
                None
            }
            (ActiveView::Artists, FocusArea::ViewSecondary) => {
                self.artists_state.move_song_selection(delta);
                None
            }
            (ActiveView::Albums, FocusArea::ViewPrimary) => {
                let _ = self.albums_state.move_selection(delta);
                None
            }
            (ActiveView::Albums, FocusArea::ViewSecondary) => {
                self.albums_state.move_song_selection(delta);
                None
            }
            (ActiveView::Queue, FocusArea::ViewPrimary) => {
                self.queue_state
                    .move_selection(delta, self.queue_titles.len());
                None
            }
            (ActiveView::Settings, FocusArea::ViewPrimary) => {
                self.settings_state.move_selection(delta);
                None
            }
            _ => None,
        }
    }

    /// 跳转到当前列表顶部/底部。
    ///
    /// # 参数
    /// - `to_end`：true 到底部，false 到顶部
    ///
    /// # 返回值
    /// - `Option<Action>`：Playlists 变化时可能返回预览加载
    pub fn jump_current_list_edge(&mut self, to_end: bool) -> Option<Action> {
        match (self.active_view, self.focus) {
            (ActiveView::Playlists, FocusArea::PlaylistList) => {
                let index = if to_end {
                    self.playlist_browser
                        .visible_playlists
                        .len()
                        .saturating_sub(1)
                } else {
                    0
                };
                match self.select_playlist_index(index) {
                    Some(crate::tui::event::Intent::Action(
                        crate::tui::event::ActionId::LoadPreview,
                    )) => Some(Action::LoadSelectedPlaylistPreview),
                    _ => None,
                }
            }
            (ActiveView::Playlists, FocusArea::PlaylistPreview) => {
                let index = if to_end {
                    self.preview_titles.len().saturating_sub(1)
                } else {
                    0
                };
                self.select_preview_index(index);
                None
            }
            (ActiveView::Songs, FocusArea::ViewPrimary) => {
                let index = if to_end {
                    self.songs_state.items.len().saturating_sub(1)
                } else {
                    0
                };
                self.songs_state.jump_selection(index);
                None
            }
            (ActiveView::Search, FocusArea::ViewPrimary) => {
                let index = if to_end {
                    self.search_state.results.len().saturating_sub(1)
                } else {
                    0
                };
                self.search_state.jump_selection(index);
                None
            }
            (ActiveView::Artists, FocusArea::ViewPrimary) => {
                let index = if to_end {
                    self.artists_state.items.len().saturating_sub(1)
                } else {
                    0
                };
                let _ = self.artists_state.jump_selection(index);
                None
            }
            (ActiveView::Albums, FocusArea::ViewPrimary) => {
                let index = if to_end {
                    self.albums_state.items.len().saturating_sub(1)
                } else {
                    0
                };
                let _ = self.albums_state.jump_selection(index);
                None
            }
            (ActiveView::Queue, FocusArea::ViewPrimary) => {
                let index = if to_end {
                    self.queue_titles.len().saturating_sub(1)
                } else {
                    0
                };
                self.queue_state
                    .jump_selection(index, self.queue_titles.len());
                None
            }
            (ActiveView::Settings, FocusArea::ViewPrimary) => {
                let index = if to_end {
                    self.settings_state.lines.len().saturating_sub(1)
                } else {
                    0
                };
                self.settings_state.jump_selection(index);
                None
            }
            _ => None,
        }
    }

    /// 返回当前视图是否需要远端懒加载。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `bool`：需要加载时为 true
    pub fn view_needs_load(&self) -> bool {
        match self.active_view {
            ActiveView::Songs => self.songs_state.needs_initial_load(),
            ActiveView::Artists => self.artists_state.needs_initial_load(),
            ActiveView::Albums => self.albums_state.needs_initial_load(),
            ActiveView::Settings => self.settings_state.needs_initial_load(),
            _ => false,
        }
    }

    /// 当前选中、可用于入队的歌曲。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Option<(i64, String)>`：song_id + title
    pub fn selected_queueable_song(&self) -> Option<(i64, String)> {
        match (self.active_view, self.focus) {
            (ActiveView::Songs, _) => self
                .songs_state
                .selected_song()
                .map(|song| (song.id, song.title.clone())),
            (ActiveView::Search, FocusArea::ViewPrimary) => self
                .search_state
                .selected_song()
                .map(|song| (song.id, song.title.clone())),
            (ActiveView::Artists, FocusArea::ViewSecondary) => self
                .artists_state
                .selected_song()
                .map(|song| (song.id, song.title.clone())),
            (ActiveView::Albums, FocusArea::ViewSecondary) => self
                .albums_state
                .selected_song()
                .map(|song| (song.id, song.title.clone())),
            _ => None,
        }
    }

    /// 用远端快照刷新本地状态。
    ///
    /// # 参数
    /// - `snapshot`：播放器快照
    ///
    /// # 返回值
    /// - 无
    pub fn apply_snapshot(&mut self, snapshot: PlayerSnapshot) {
        let current_song = snapshot.current_song.clone();
        self.current_track_song_id = current_song.as_ref().map(|song| song.song_id);
        self.queue_titles = snapshot.queue_preview.clone();
        self.queue_state.clamp_to_len(self.queue_titles.len());
        self.runtime.generation = snapshot.version;
        self.runtime.playback_state = snapshot.playback_state.clone();
        self.runtime.current_song_id = current_song.as_ref().map(|song| song.song_id);
        self.runtime.current_index = snapshot.queue_index;
        self.runtime.position_seconds = snapshot.position_seconds;
        self.runtime.duration_seconds = current_song.and_then(|song| song.duration_seconds);
        self.runtime.playback_mode = if snapshot.shuffle_enabled {
            crate::core::model::playback_mode::PlaybackMode::Shuffle
        } else if snapshot.repeat_mode == "one" {
            crate::core::model::playback_mode::PlaybackMode::RepeatOne
        } else {
            crate::core::model::playback_mode::PlaybackMode::Ordered
        };
        self.runtime.volume_percent = snapshot.volume_percent;
        self.runtime.muted = snapshot.muted;
        self.runtime.last_error_code = snapshot.last_error.as_ref().map(|error| error.code.clone());
        self.playback_clock
            .apply_runtime(&self.runtime, std::time::Instant::now());
        self.player = snapshot;
    }

    /// 缓存一份曲目低频内容快照。
    ///
    /// # 参数
    /// - `content`：待缓存的曲目内容
    ///
    /// # 返回值
    /// - 无
    pub fn cache_track_content(
        &mut self,
        content: crate::core::model::track_content::TrackContentSnapshot,
    ) {
        self.track_content_cache.insert(content.song_id, content);
    }

    /// 绑定当前播放歌曲到封面缓存焦点。
    ///
    /// # 参数
    /// - `song_id`：当前歌曲 ID
    ///
    /// # 返回值
    /// - 无
    pub fn set_cover_focus_song(&mut self, song_id: Option<i64>) {
        self.cover_cache.set_active_song(song_id);
    }

    /// 应用后台封面加载结果。
    ///
    /// # 参数
    /// - `result`：加载结果
    ///
    /// # 返回值
    /// - 无
    pub fn apply_cover_load_result(&mut self, result: crate::tui::cover::CoverLoadResult) {
        self.cover_cache.apply_load_result(result);
    }

    /// 返回当前封面状态摘要（含加载/失败）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `String`：摘要文案
    pub fn current_cover_status_summary(&self) -> String {
        let source_summary = self
            .current_track_song_id
            .and_then(|song_id| self.track_content_cache.get(&song_id))
            .and_then(|content| content.artwork.as_ref())
            .map(|artwork| artwork.terminal_summary.as_str())
            .or(self.current_track_cover_summary.as_deref());
        crate::tui::cover::cover_status_summary(
            self.cover_cache.active_slot(),
            self.cover_protocol,
            source_summary,
        )
    }

    /// 应用一份新的轻量播放运行时快照。
    ///
    /// # 参数
    /// - `runtime`：新的轻量播放运行时快照
    ///
    /// # 返回值
    /// - 无
    pub fn apply_runtime_snapshot(
        &mut self,
        runtime: crate::core::model::playback_runtime::PlaybackRuntimeSnapshot,
    ) {
        self.apply_runtime_snapshot_at(runtime, std::time::Instant::now());
    }

    /// 在指定时刻应用一份新的轻量播放运行时快照。
    ///
    /// # 参数
    /// - `runtime`：新的轻量播放运行时快照
    /// - `now`：当前本地单调时钟时间
    ///
    /// # 返回值
    /// - 无
    pub fn apply_runtime_snapshot_at(
        &mut self,
        runtime: crate::core::model::playback_runtime::PlaybackRuntimeSnapshot,
        now: std::time::Instant,
    ) {
        self.current_track_song_id = runtime.current_song_id;
        self.playback_clock.apply_runtime(&runtime, now);
        self.runtime = runtime;
        if matches!(
            self.lyric_follow_state.mode(),
            crate::tui::lyrics::LyricFollowMode::FollowCurrent
        ) {
            self.follow_current_lyric(now);
        }
    }

    /// 返回当前应高亮的歌词行索引。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Option<usize>`：命中时返回歌词行索引
    pub fn current_lyric_index(&self) -> Option<usize> {
        self.current_lyric_index_at(std::time::Instant::now())
    }

    /// 返回指定时刻应高亮的歌词行索引。
    ///
    /// # 参数
    /// - `now`：当前本地单调时钟时间
    ///
    /// # 返回值
    /// - `Option<usize>`：命中时返回歌词行索引
    pub fn current_lyric_index_at(&self, now: std::time::Instant) -> Option<usize> {
        let song_id = self.current_track_song_id?;
        let content = self.track_content_cache.get(&song_id)?;
        let position = self.playback_clock.display_position(now)?;
        content.current_lyric_index(position)
    }

    /// 返回当前本地播放时钟。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `&crate::tui::playback_clock::PlaybackClock`：当前本地播放时钟
    pub fn playback_clock(&self) -> &crate::tui::playback_clock::PlaybackClock {
        &self.playback_clock
    }

    /// 按当前时间推进歌词跟随状态机，并在恢复后重新对齐当前句。
    ///
    /// # 参数
    /// - `now`：当前本地单调时钟时间
    ///
    /// # 返回值
    /// - 无
    pub fn tick_lyrics(&mut self, now: std::time::Instant) {
        self.lyric_follow_state.tick(now);
        if matches!(
            self.lyric_follow_state.mode(),
            crate::tui::lyrics::LyricFollowMode::ResumePending
        ) && self.lyric_follow_state.should_resume(now)
        {
            self.lyric_follow_state.resume_now();
        }

        if matches!(
            self.lyric_follow_state.mode(),
            crate::tui::lyrics::LyricFollowMode::FollowCurrent
        ) {
            self.follow_current_lyric(now);
        }
    }

    /// 手动滚动歌词视口并暂停自动跟随。
    ///
    /// # 参数
    /// - `delta`：滚动偏移，负数向上，正数向下
    /// - `now`：当前本地单调时钟时间
    ///
    /// # 返回值
    /// - 无
    pub fn scroll_lyrics(&mut self, delta: isize, now: std::time::Instant) {
        let Some(song_id) = self.current_track_song_id else {
            return;
        };
        let Some(content) = self.track_content_cache.get(&song_id) else {
            return;
        };

        self.lyric_follow_state.on_manual_scroll(now);
        let max_scroll = content
            .lyrics
            .len()
            .saturating_sub(self.lyric_viewport.visible_height.max(1));
        self.lyric_viewport.scroll_top = if delta.is_negative() {
            self.lyric_viewport
                .scroll_top
                .saturating_sub(delta.unsigned_abs())
        } else {
            (self.lyric_viewport.scroll_top + delta as usize).min(max_scroll)
        };
    }

    /// 立即恢复歌词自动跟随并重新对齐当前句。
    ///
    /// # 参数
    /// - `now`：当前本地单调时钟时间
    ///
    /// # 返回值
    /// - 无
    pub fn resume_lyric_follow(&mut self, now: std::time::Instant) {
        self.lyric_follow_state.resume_now();
        self.follow_current_lyric(now);
    }

    /// 标记当前存在一个等待远端确认的运行时动作。
    ///
    /// # 参数
    /// - `action`：等待确认的动作
    ///
    /// # 返回值
    /// - 无
    pub fn mark_pending_runtime_action(&mut self, action: crate::tui::event::ActionId) {
        self.pending_runtime_action = Some(action);
    }

    /// 清除当前等待确认的运行时动作。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - 无
    pub fn clear_pending_runtime_action(&mut self) {
        self.pending_runtime_action = None;
    }

    /// 返回当前等待确认的运行时动作。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Option<crate::tui::event::ActionId>`：当前等待确认的动作
    pub fn pending_runtime_action(&self) -> Option<crate::tui::event::ActionId> {
        self.pending_runtime_action
    }

    /// 标记当前存在一个等待 runtime 确认的歌单切歌请求。
    ///
    /// # 参数
    /// - `source_name`：目标来源名
    /// - `target_song_id`：目标歌曲 ID
    /// - `target_index`：目标来源内索引
    ///
    /// # 返回值
    /// - 无
    pub fn mark_pending_playlist_play(
        &mut self,
        source_name: String,
        target_song_id: i64,
        target_index: usize,
    ) {
        self.pending_playlist_play = Some(PendingPlaylistPlay {
            source_name,
            target_song_id,
            target_index,
        });
    }

    /// 清除当前等待确认的歌单切歌请求。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - 无
    pub fn clear_pending_playlist_play(&mut self) {
        self.pending_playlist_play = None;
    }

    /// 返回当前等待确认的歌单切歌请求。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Option<&PendingPlaylistPlay>`：当前等待确认的歌单切歌请求
    pub fn pending_playlist_play(&self) -> Option<&PendingPlaylistPlay> {
        self.pending_playlist_play.as_ref()
    }

    /// 为测试填充一组带当前高亮行的歌词面板数据。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - 无
    pub fn load_fake_lyrics_panel_for_test(&mut self) {
        self.current_track_song_id = Some(7);
        self.lyric_viewport.visible_height = 4;
        self.cache_track_content(crate::core::model::track_content::TrackContentSnapshot {
            song_id: 7,
            title: "Blue Bird".to_string(),
            duration_seconds: Some(212.0),
            artwork: None,
            lyrics: vec![
                crate::core::model::track_content::LyricLine {
                    timestamp_seconds: 0.0,
                    text: "line 0".to_string(),
                },
                crate::core::model::track_content::LyricLine {
                    timestamp_seconds: 1.0,
                    text: "line 1".to_string(),
                },
                crate::core::model::track_content::LyricLine {
                    timestamp_seconds: 2.0,
                    text: "line 2".to_string(),
                },
                crate::core::model::track_content::LyricLine {
                    timestamp_seconds: 3.0,
                    text: "line 3".to_string(),
                },
            ],
            refresh_token: "fake-lyrics".to_string(),
        });
        self.apply_runtime_snapshot(
            crate::core::model::playback_runtime::PlaybackRuntimeSnapshot {
                generation: 1,
                playback_state: "playing".to_string(),
                current_source_ref: Some("Favorites".to_string()),
                current_song_id: Some(7),
                current_index: Some(0),
                position_seconds: Some(2.1),
                duration_seconds: Some(212.0),
                playback_mode: crate::core::model::playback_mode::PlaybackMode::Ordered,
                volume_percent: 100,
                muted: false,
                last_error_code: None,
            },
        );
    }

    /// 为测试填充一组较长标题的曲目预览列表。
    ///
    /// # 参数
    /// - `count`：要生成的预览条目数量
    ///
    /// # 返回值
    /// - 无
    pub fn load_fake_track_list_for_test(&mut self, count: usize) {
        self.preview_songs = (0..count)
            .map(|index| PreviewSongRow {
                song_id: index as i64 + 1,
                title: format!("A very long preview title number {index} for truncation"),
            })
            .collect();
        self.preview_titles = self
            .preview_songs
            .iter()
            .map(|song| song.title.clone())
            .collect();
        self.track_viewport.scroll_top = 0;
    }

    /// 为测试同步预览列表视口。
    ///
    /// # 参数
    /// - `visible_height`：可见高度
    ///
    /// # 返回值
    /// - 无
    pub fn sync_viewports_for_test(&mut self, visible_height: usize) {
        self.track_viewport.visible_height = visible_height;
        self.track_viewport
            .follow_selection(self.selected_preview_index, self.preview_titles.len());
    }

    /// 用 TUI 聚合快照刷新本地状态。
    ///
    /// # 参数
    /// - `snapshot`：TUI 聚合快照
    ///
    /// # 返回值
    /// - 无
    pub fn apply_tui_snapshot(&mut self, snapshot: crate::core::model::tui::TuiSnapshot) {
        let crate::core::model::tui::TuiSnapshot {
            player,
            active_task,
            playlist_browser,
            current_track,
        } = snapshot;

        self.current_track_song_id = current_track.song_id;
        self.current_track_lyrics = current_track.lyrics;
        self.current_track_cover_summary = None;
        self.apply_snapshot(player);
        self.active_task = active_task;
        self.apply_playlist_browser_snapshot(playlist_browser);
        // 不强制重置 active_view：多视图切换应在用户操作下保留。

        let selected_still_exists = self
            .selected_playlist_name
            .as_ref()
            .is_some_and(|selected| {
                self.playlist_browser
                    .visible_playlists
                    .iter()
                    .any(|playlist| &playlist.name == selected)
            });

        if !selected_still_exists {
            self.selected_playlist_name = self
                .playlist_browser
                .default_selected_playlist
                .clone()
                .or_else(|| {
                    self.playlist_browser
                        .visible_playlists
                        .first()
                        .map(|playlist| playlist.name.clone())
                });
        }

        self.playlist_state.select(
            self.playlist_browser
                .visible_playlists
                .iter()
                .position(|playlist| Some(playlist.name.as_str()) == self.selected_playlist_name()),
        );
    }

    /// 仅用新的歌单浏览快照刷新低频浏览态。
    ///
    /// # 参数
    /// - `playlist_browser`：新的歌单浏览快照
    ///
    /// # 返回值
    /// - 无
    pub fn apply_playlist_browser_snapshot(
        &mut self,
        playlist_browser: crate::core::model::tui::PlaylistBrowserSnapshot,
    ) {
        self.preview_reload_needed = self
            .preview_name
            .as_ref()
            .and_then(|preview_name| {
                playlist_browser
                    .visible_playlists
                    .iter()
                    .find(|playlist| &playlist.name == preview_name)
                    .map(|playlist| playlist.count != self.preview_songs.len())
            })
            .unwrap_or(false);
        self.playlist_browser = playlist_browser;
    }

    /// 返回当前选中的歌单名。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Option<&str>`：当前选中的歌单名
    pub fn selected_playlist_name(&self) -> Option<&str> {
        self.selected_playlist_name.as_deref()
    }

    /// 按索引切换当前歌单选择。
    ///
    /// # 参数
    /// - `index`：目标歌单索引
    ///
    /// # 返回值
    /// - `Option<crate::tui::event::Intent>`：选择变化时返回后续要执行的意图
    pub fn select_playlist_index(&mut self, index: usize) -> Option<crate::tui::event::Intent> {
        let next_name = self
            .playlist_browser
            .visible_playlists
            .get(index)
            .map(|playlist| playlist.name.clone())?;

        self.focus = FocusArea::PlaylistList;
        if self.selected_playlist_name.as_deref() == Some(next_name.as_str()) {
            return None;
        }

        self.selected_playlist_name = Some(next_name);
        self.playlist_state.select(Some(index));
        self.preview_name = None;
        self.preview_error = None;
        self.preview_loading = false;
        self.preview_songs.clear();
        self.preview_titles.clear();
        self.selected_preview_index = 0;
        self.preview_state.select(None);
        Some(crate::tui::event::Intent::Action(
            crate::tui::event::ActionId::LoadPreview,
        ))
    }

    /// 返回当前选中的预览索引。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `usize`：当前选中的预览索引
    pub fn selected_preview_index(&self) -> usize {
        self.selected_preview_index
    }

    /// 按索引切换当前预览选择。
    ///
    /// # 参数
    /// - `index`：目标预览索引
    ///
    /// # 返回值
    /// - 无
    pub fn select_preview_index(&mut self, index: usize) {
        if index < self.preview_titles.len() {
            self.focus = FocusArea::PlaylistPreview;
            self.selected_preview_index = index;
            self.preview_state.select(Some(index));
            self.track_viewport
                .follow_selection(index, self.preview_titles.len());
        }
    }

    /// 写入当前歌单预览。
    ///
    /// # 参数
    /// - `preview`：歌单预览响应
    ///
    /// # 返回值
    /// - 无
    pub fn set_playlist_preview(
        &mut self,
        preview: &crate::api::playlist::PlaylistPreviewResponse,
    ) {
        self.preview_name = Some(preview.name.clone());
        self.preview_songs = preview
            .songs
            .iter()
            .map(|song| PreviewSongRow {
                song_id: song.id,
                title: song.title.clone(),
            })
            .collect();
        self.preview_titles = self
            .preview_songs
            .iter()
            .map(|song| song.title.clone())
            .collect();
        self.preview_loading = false;
        self.preview_error = None;
        self.preview_reload_needed = false;
        if self.selected_preview_index >= self.preview_titles.len() {
            self.selected_preview_index = self.preview_titles.len().saturating_sub(1);
        }
        self.preview_state
            .select((!self.preview_titles.is_empty()).then_some(self.selected_preview_index));
        self.track_viewport
            .follow_selection(self.selected_preview_index, self.preview_titles.len());
    }

    /// 标记歌单预览正在加载。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - 无
    pub fn set_playlist_preview_loading(&mut self) {
        self.preview_loading = true;
        self.preview_error = None;
        self.preview_reload_needed = false;
        self.preview_state.select(None);
    }

    /// 写入歌单预览错误。
    ///
    /// # 参数
    /// - `message`：错误信息
    ///
    /// # 返回值
    /// - 无
    pub fn set_playlist_preview_error(&mut self, message: impl Into<String>) {
        self.preview_loading = false;
        self.preview_error = Some(message.into());
        self.preview_reload_needed = false;
        self.preview_songs.clear();
        self.preview_titles.clear();
        self.selected_preview_index = 0;
        self.preview_state.select(None);
    }

    /// 设置当前启动目录上下文。
    ///
    /// # 参数
    /// - `launch_cwd`：启动时捕获的当前目录
    ///
    /// # 返回值
    /// - 无
    pub fn set_launch_cwd(&mut self, launch_cwd: impl Into<String>) {
        self.launch_cwd = Some(launch_cwd.into());
    }

    /// 设置当前启动来源标签。
    ///
    /// # 参数
    /// - `source_label`：来源标签
    ///
    /// # 返回值
    /// - 无
    pub fn set_source_label(&mut self, source_label: impl Into<String>) {
        self.source_label = Some(source_label.into());
    }

    /// 返回当前是否需要根据最新 count 重拉预览。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `bool`：是否需要重拉预览
    pub fn preview_reload_needed(&self) -> bool {
        self.preview_reload_needed
    }

    /// 根据当前快照生成底部状态栏文案。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `String`：底部状态栏文本
    pub fn footer_status(&self) -> String {
        if let Some(error) = &self.player.last_error {
            return format!("ERR {}: {}", error.code, error.message);
        }

        let volume = if self.player.muted {
            "muted".to_string()
        } else {
            self.player.volume_percent.to_string()
        };

        let mut status = format!(
            "{} | backend={} | queue={} | prev={} | next={} | vol={} | repeat={} | shuffle={}",
            self.player.playback_state,
            self.player.backend_name,
            self.player.queue_len,
            self.player.has_prev,
            self.player.has_next,
            volume,
            self.player.repeat_mode,
            self.player.shuffle_enabled
        );

        if let Some(backend_notice) = &self.player.backend_notice {
            status.push_str(" | backend_notice=");
            status.push_str(backend_notice);
        }

        if let Some(source_label) = &self.source_label {
            status.push_str(" | source=");
            status.push_str(source_label);
        }

        if let Some(startup_notice) = &self.startup_notice {
            status.push_str(" | notice=");
            status.push_str(startup_notice);
        }

        if self.footer_hints_enabled {
            status.push_str(" | hints=Space Play/Pause ? Help q Quit");
        }

        status
    }

    /// 生成队列面板要显示的文本行。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Vec<String>`：队列面板的可显示文本行
    pub fn render_queue_lines(&self) -> Vec<String> {
        if self.queue_titles.is_empty() {
            return vec!["No tracks loaded".to_string()];
        }

        self.queue_titles
            .iter()
            .enumerate()
            .map(|(index, title)| {
                if self.player.queue_index == Some(index) {
                    format!("> {title}")
                } else {
                    format!("  {title}")
                }
            })
            .collect()
    }

    /// 计算当前屏幕布局。
    ///
    /// # 参数
    /// - `area`：可用矩形区域
    ///
    /// # 返回值
    /// - `AppLayout`：拆分后的 TUI 布局
    pub fn layout(&self, area: Rect) -> crate::tui::ui::layout::AppLayout {
        crate::tui::ui::layout::split(area, self.active_task.is_some())
    }

    /// 按显示宽度格式化歌曲标题。
    ///
    /// # 参数
    /// - `title`：原始标题
    /// - `width`：可用宽度
    ///
    /// # 返回值
    /// - `String`：适配宽度后的显示文本
    pub fn format_song_title(&self, title: &str, width: usize) -> String {
        crate::tui::ui::content::render_song_title(title, width)
    }

    /// 基于当前活动任务生成顶部任务栏文案。
    ///
    /// # 参数
    /// - `renderer`：运行时模板渲染器
    /// - `settings`：全局配置
    /// - `width`：可用显示宽度
    ///
    /// # 返回值
    /// - `Option<String>`：任务栏文案；无活动任务时返回 `None`
    pub fn task_bar_text(
        &self,
        renderer: &crate::core::runtime_templates::RuntimeTemplateRenderer,
        settings: &crate::core::config::settings::Settings,
        width: usize,
    ) -> Option<String> {
        let task = self.active_task.as_ref()?;
        let key = match task.phase {
            crate::core::model::runtime_task::RuntimeTaskPhase::Completed => {
                crate::core::runtime_templates::RuntimeTemplateKey::TuiScanDone
            }
            crate::core::model::runtime_task::RuntimeTaskPhase::Failed => {
                crate::core::runtime_templates::RuntimeTemplateKey::TuiScanFailed
            }
            _ => crate::core::runtime_templates::RuntimeTemplateKey::TuiScanActive,
        };

        let rendered = renderer.render(
            settings,
            key,
            serde_json::json!({
                "source_label": task.source_label.as_str(),
                "discovered_count": task.discovered_count,
                "indexed_count": task.indexed_count,
                "queued_count": task.queued_count,
                "current_item_name": task.current_item_name.clone(),
                "error_message": task.last_error.clone(),
            }),
        );

        Some(crate::tui::ui::content::render_song_title(&rendered, width))
    }

    /// 在跟随模式下让歌词视口对齐当前句。
    ///
    /// # 参数
    /// - `now`：当前本地单调时钟时间
    ///
    /// # 返回值
    /// - 无
    fn follow_current_lyric(&mut self, now: std::time::Instant) {
        let Some(song_id) = self.current_track_song_id else {
            return;
        };
        let Some(content) = self.track_content_cache.get(&song_id) else {
            return;
        };
        let Some(current_index) = self.current_lyric_index_at(now) else {
            return;
        };

        self.lyric_viewport
            .follow_selection(current_index, content.lyrics.len());
    }
}

#[cfg(test)]
mod tests;
