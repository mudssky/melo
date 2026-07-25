//! TUI 多视图：视图枚举、状态与渲染分发。

pub mod albums;
pub mod artists;
pub mod fetch;
pub mod queue;
pub mod search;
pub mod settings;
pub mod songs;

use ratatui::layout::Rect;
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, Paragraph};

pub use albums::AlbumsState;
pub use artists::ArtistsState;
pub use queue::QueueState;
pub use search::SearchState;
pub use settings::SettingsState;
pub use songs::SongsState;

/// TUI 核心视图种类（一期 §12.1）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ViewKind {
    /// 歌单浏览（默认 playlist-first）。
    Playlists,
    /// 全库歌曲列表。
    Songs,
    /// 艺术家列表。
    Artists,
    /// 专辑列表。
    Albums,
    /// 播放队列。
    Queue,
    /// 搜索。
    Search,
    /// 只读设置。
    Settings,
    /// 帮助（复用现有 help 弹层语义）。
    Help,
}

impl ViewKind {
    /// 返回侧边栏展示顺序的全部视图。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `&'static [ViewKind]`：固定顺序的视图列表
    pub fn all() -> &'static [ViewKind] {
        &[
            ViewKind::Songs,
            ViewKind::Playlists,
            ViewKind::Artists,
            ViewKind::Albums,
            ViewKind::Queue,
            ViewKind::Search,
            ViewKind::Settings,
            ViewKind::Help,
        ]
    }

    /// 返回视图的侧边栏标题。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `&'static str`：展示用标题
    pub fn title(self) -> &'static str {
        match self {
            ViewKind::Songs => "Songs",
            ViewKind::Playlists => "Playlists",
            ViewKind::Artists => "Artists",
            ViewKind::Albums => "Albums",
            ViewKind::Queue => "Queue",
            ViewKind::Search => "Search",
            ViewKind::Settings => "Settings",
            ViewKind::Help => "Help",
        }
    }

    /// 将 1-based 数字键映射到视图。
    ///
    /// # 参数
    /// - `n`：数字键 1..=8
    ///
    /// # 返回值
    /// - `Option<ViewKind>`：命中时返回对应视图
    pub fn from_digit(n: u8) -> Option<ViewKind> {
        let index = n.checked_sub(1)? as usize;
        Self::all().get(index).copied()
    }

    /// 返回视图在 `all()` 中的下标。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `usize`：0-based 下标
    pub fn index(self) -> usize {
        Self::all()
            .iter()
            .position(|view| *view == self)
            .unwrap_or(0)
    }
}

/// 通用列表行（歌曲摘要）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SongRow {
    /// 歌曲 ID。
    pub id: i64,
    /// 标题。
    pub title: String,
}

/// 渲染非 Playlists 视图的主内容区。
///
/// # 参数
/// - `frame`：当前帧
/// - `app`：TUI 状态
/// - `layout`：主布局
/// - `theme`：主题
///
/// # 返回值
/// - 无
pub fn render_active_view(
    frame: &mut ratatui::Frame,
    app: &mut crate::tui::app::App,
    layout: crate::tui::ui::layout::AppLayout,
    theme: crate::tui::theme::Theme,
) {
    match app.active_view {
        ViewKind::Playlists => {
            // Playlists 仍由 run.rs 既有 playlist 渲染路径处理。
        }
        ViewKind::Songs => render_songs(frame, app, layout, theme),
        ViewKind::Artists => render_artists(frame, app, layout, theme),
        ViewKind::Albums => render_albums(frame, app, layout, theme),
        ViewKind::Queue => render_queue(frame, app, layout, theme),
        ViewKind::Search => render_search(frame, app, layout, theme),
        ViewKind::Settings => render_settings(frame, app, layout, theme),
        ViewKind::Help => {
            // Help 继续使用 show_help 弹层，这里只铺底提示。
            frame.render_widget(
                Paragraph::new("按 ? 或 Esc 关闭帮助").block(
                    Block::default()
                        .borders(Borders::ALL)
                        .title("Help")
                        .border_style(theme.pane_border),
                ),
                layout.content_body,
            );
        }
    }
}

/// 渲染 Songs 视图。
///
/// # 参数
/// - `frame`：当前帧
/// - `app`：TUI 状态
/// - `layout`：主布局
/// - `theme`：主题
///
/// # 返回值
/// - 无
fn render_songs(
    frame: &mut ratatui::Frame,
    app: &mut crate::tui::app::App,
    layout: crate::tui::ui::layout::AppLayout,
    theme: crate::tui::theme::Theme,
) {
    let focused = app.focus == crate::tui::app::FocusArea::ViewPrimary;
    let border = if focused {
        theme.focused_border
    } else {
        theme.pane_border
    };
    let title = format!(
        "Songs ({}/{})",
        app.songs_state.items.len(),
        app.songs_state.total
    );
    let lines = if let Some(error) = &app.songs_state.error {
        vec![format!("error: {error}")]
    } else if app.songs_state.loading && app.songs_state.items.is_empty() {
        vec!["loading...".to_string()]
    } else if app.songs_state.items.is_empty() {
        vec!["(empty library)".to_string()]
    } else {
        app.songs_state
            .items
            .iter()
            .enumerate()
            .map(|(index, song)| {
                let marker = if index == app.songs_state.selected {
                    ">"
                } else {
                    " "
                };
                format!("{marker} {}", song.title)
            })
            .collect()
    };
    frame.render_widget(
        Paragraph::new(lines.join("\n")).block(
            Block::default()
                .borders(Borders::ALL)
                .title(title)
                .border_style(border),
        ),
        layout.content_body,
    );
}

/// 渲染 Artists 视图（左列表 + 右联动歌曲）。
///
/// # 参数
/// - `frame`：当前帧
/// - `app`：TUI 状态
/// - `layout`：主布局
/// - `theme`：主题
///
/// # 返回值
/// - 无
fn render_artists(
    frame: &mut ratatui::Frame,
    app: &mut crate::tui::app::App,
    layout: crate::tui::ui::layout::AppLayout,
    theme: crate::tui::theme::Theme,
) {
    let primary_border = if app.focus == crate::tui::app::FocusArea::ViewPrimary {
        theme.focused_border
    } else {
        theme.pane_border
    };
    let secondary_border = if app.focus == crate::tui::app::FocusArea::ViewSecondary {
        theme.focused_border
    } else {
        theme.pane_border
    };

    let artist_lines = if let Some(error) = &app.artists_state.error {
        vec![format!("error: {error}")]
    } else if app.artists_state.loading && app.artists_state.items.is_empty() {
        vec!["loading...".to_string()]
    } else if app.artists_state.items.is_empty() {
        vec!["(no artists)".to_string()]
    } else {
        app.artists_state
            .items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let marker = if index == app.artists_state.selected {
                    ">"
                } else {
                    " "
                };
                format!("{marker} {}", item.name)
            })
            .collect()
    };

    let song_lines = if app.artists_state.songs_loading {
        vec!["loading songs...".to_string()]
    } else if app.artists_state.songs.is_empty() {
        vec!["(select artist)".to_string()]
    } else {
        app.artists_state
            .songs
            .iter()
            .enumerate()
            .map(|(index, song)| {
                let marker = if index == app.artists_state.song_selected {
                    ">"
                } else {
                    " "
                };
                format!("{marker} {}", song.title)
            })
            .collect()
    };

    frame.render_widget(
        Paragraph::new(artist_lines.join("\n")).block(
            Block::default()
                .borders(Borders::ALL)
                .title("Artists")
                .border_style(primary_border),
        ),
        layout.content_tracks,
    );
    frame.render_widget(
        Paragraph::new(song_lines.join("\n")).block(
            Block::default()
                .borders(Borders::ALL)
                .title("Artist Songs")
                .border_style(secondary_border),
        ),
        layout.content_detail,
    );
}

/// 渲染 Albums 视图。
///
/// # 参数
/// - `frame`：当前帧
/// - `app`：TUI 状态
/// - `layout`：主布局
/// - `theme`：主题
///
/// # 返回值
/// - 无
fn render_albums(
    frame: &mut ratatui::Frame,
    app: &mut crate::tui::app::App,
    layout: crate::tui::ui::layout::AppLayout,
    theme: crate::tui::theme::Theme,
) {
    let primary_border = if app.focus == crate::tui::app::FocusArea::ViewPrimary {
        theme.focused_border
    } else {
        theme.pane_border
    };
    let secondary_border = if app.focus == crate::tui::app::FocusArea::ViewSecondary {
        theme.focused_border
    } else {
        theme.pane_border
    };

    let album_lines = if let Some(error) = &app.albums_state.error {
        vec![format!("error: {error}")]
    } else if app.albums_state.loading && app.albums_state.items.is_empty() {
        vec!["loading...".to_string()]
    } else if app.albums_state.items.is_empty() {
        vec!["(no albums)".to_string()]
    } else {
        app.albums_state
            .items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let marker = if index == app.albums_state.selected {
                    ">"
                } else {
                    " "
                };
                let year = item
                    .year
                    .map(|value| format!(" ({value})"))
                    .unwrap_or_default();
                format!("{marker} {}{year}", item.title)
            })
            .collect()
    };

    let song_lines = if app.albums_state.songs_loading {
        vec!["loading songs...".to_string()]
    } else if app.albums_state.songs.is_empty() {
        vec!["(select album)".to_string()]
    } else {
        app.albums_state
            .songs
            .iter()
            .enumerate()
            .map(|(index, song)| {
                let marker = if index == app.albums_state.song_selected {
                    ">"
                } else {
                    " "
                };
                format!("{marker} {}", song.title)
            })
            .collect()
    };

    frame.render_widget(
        Paragraph::new(album_lines.join("\n")).block(
            Block::default()
                .borders(Borders::ALL)
                .title("Albums")
                .border_style(primary_border),
        ),
        layout.content_tracks,
    );
    frame.render_widget(
        Paragraph::new(song_lines.join("\n")).block(
            Block::default()
                .borders(Borders::ALL)
                .title("Album Songs")
                .border_style(secondary_border),
        ),
        layout.content_detail,
    );
}

/// 渲染 Queue 视图。
///
/// # 参数
/// - `frame`：当前帧
/// - `app`：TUI 状态
/// - `layout`：主布局
/// - `theme`：主题
///
/// # 返回值
/// - 无
fn render_queue(
    frame: &mut ratatui::Frame,
    app: &mut crate::tui::app::App,
    layout: crate::tui::ui::layout::AppLayout,
    theme: crate::tui::theme::Theme,
) {
    let border = if app.focus == crate::tui::app::FocusArea::ViewPrimary {
        theme.focused_border
    } else {
        theme.pane_border
    };
    let titles = if app.queue_titles.is_empty() {
        vec!["(queue empty)".to_string()]
    } else {
        app.queue_titles
            .iter()
            .enumerate()
            .map(|(index, title)| {
                let marker = if Some(index) == app.player.queue_index {
                    "*"
                } else if index == app.queue_state.selected {
                    ">"
                } else {
                    " "
                };
                format!("{marker} {title}")
            })
            .collect()
    };
    frame.render_widget(
        Paragraph::new(titles.join("\n")).block(
            Block::default()
                .borders(Borders::ALL)
                .title(format!("Queue ({})", app.queue_titles.len()))
                .border_style(border),
        ),
        layout.content_body,
    );
}

/// 渲染 Search 视图。
///
/// # 参数
/// - `frame`：当前帧
/// - `app`：TUI 状态
/// - `layout`：主布局
/// - `theme`：主题
///
/// # 返回值
/// - 无
fn render_search(
    frame: &mut ratatui::Frame,
    app: &mut crate::tui::app::App,
    layout: crate::tui::ui::layout::AppLayout,
    theme: crate::tui::theme::Theme,
) {
    let input_border = if app.focus == crate::tui::app::FocusArea::SearchInput {
        theme.focused_border
    } else {
        theme.pane_border
    };
    let result_border = if app.focus == crate::tui::app::FocusArea::ViewPrimary {
        theme.focused_border
    } else {
        theme.pane_border
    };

    let query_display = if app.search_state.query.is_empty() {
        "_".to_string()
    } else {
        app.search_state.query.clone()
    };
    frame.render_widget(
        Paragraph::new(format!("/ {query_display}")).block(
            Block::default()
                .borders(Borders::ALL)
                .title("Search Query (Enter 提交)")
                .border_style(input_border),
        ),
        layout.content_header,
    );

    let result_lines = if let Some(error) = &app.search_state.error {
        vec![format!("error: {error}")]
    } else if app.search_state.loading {
        vec!["searching...".to_string()]
    } else if app.search_state.results.is_empty() {
        vec!["(no results)".to_string()]
    } else {
        app.search_state
            .results
            .iter()
            .enumerate()
            .map(|(index, song)| {
                let marker = if index == app.search_state.selected {
                    ">"
                } else {
                    " "
                };
                format!("{marker} {}", song.title)
            })
            .collect()
    };
    frame.render_widget(
        Paragraph::new(result_lines.join("\n")).block(
            Block::default()
                .borders(Borders::ALL)
                .title(format!("Results ({})", app.search_state.results.len()))
                .border_style(result_border),
        ),
        layout.content_body,
    );
}

/// 渲染 Settings 视图。
///
/// # 参数
/// - `frame`：当前帧
/// - `app`：TUI 状态
/// - `layout`：主布局
/// - `theme`：主题
///
/// # 返回值
/// - 无
fn render_settings(
    frame: &mut ratatui::Frame,
    app: &mut crate::tui::app::App,
    layout: crate::tui::ui::layout::AppLayout,
    theme: crate::tui::theme::Theme,
) {
    let border = if app.focus == crate::tui::app::FocusArea::ViewPrimary {
        theme.focused_border
    } else {
        theme.pane_border
    };
    let lines = if let Some(error) = &app.settings_state.error {
        vec![format!("error: {error}")]
    } else if app.settings_state.loading && app.settings_state.lines.is_empty() {
        vec!["loading...".to_string()]
    } else if app.settings_state.lines.is_empty() {
        vec!["(no config)".to_string()]
    } else {
        app.settings_state
            .lines
            .iter()
            .enumerate()
            .map(|(index, line)| {
                let marker = if index == app.settings_state.selected {
                    ">"
                } else {
                    " "
                };
                format!("{marker} {line}")
            })
            .collect()
    };
    frame.render_widget(
        Paragraph::new(lines.join("\n")).block(
            Block::default()
                .borders(Borders::ALL)
                .title("Settings (read-only)")
                .border_style(border),
        ),
        layout.content_body,
    );
}

/// 渲染左侧视图导航栏。
///
/// # 参数
/// - `frame`：当前帧
/// - `area`：侧边栏区域
/// - `app`：TUI 状态
/// - `theme`：主题
///
/// # 返回值
/// - 无
pub fn render_view_nav(
    frame: &mut ratatui::Frame,
    area: Rect,
    app: &crate::tui::app::App,
    theme: crate::tui::theme::Theme,
) {
    let items: Vec<ListItem> = ViewKind::all()
        .iter()
        .enumerate()
        .map(|(index, view)| {
            let selected = *view == app.active_view;
            let style = if selected {
                theme.selected_row
            } else {
                ratatui::style::Style::default()
            };
            ListItem::new(format!("{} {}", index + 1, view.title())).style(style)
        })
        .collect();

    let list = List::new(items).block(
        Block::default()
            .borders(Borders::ALL)
            .title("Views")
            .border_style(theme.pane_border),
    );
    frame.render_widget(list, area);
}

/// 清空指定区域（视图切换时避免残影）。
///
/// # 参数
/// - `frame`：当前帧
/// - `area`：区域
///
/// # 返回值
/// - 无
pub fn clear_area(frame: &mut ratatui::Frame, area: Rect) {
    frame.render_widget(Clear, area);
}
