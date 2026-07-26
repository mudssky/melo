use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::text::{Line, Text};
use ratatui::widgets::{Block, Borders, Paragraph};

/// 生成右侧详情区要展示的文本行。
///
/// # 参数
/// - `app`：当前 TUI 状态
///
/// # 返回值
/// - `Vec<String>`：详情区文本行
pub fn render_detail_lines(app: &crate::tui::app::App) -> Vec<String> {
    render_detail_lines_at(app, std::time::Instant::now())
}

/// 在指定时刻生成右侧详情区要展示的文本行。
///
/// # 参数
/// - `app`：当前 TUI 状态
/// - `now`：当前本地单调时钟时间
///
/// # 返回值
/// - `Vec<String>`：详情区文本行
pub fn render_detail_lines_at(app: &crate::tui::app::App, now: std::time::Instant) -> Vec<String> {
    let mut lines = Vec::new();

    if let Some(song) = app.player.current_song.as_ref() {
        lines.push(format!("当前曲目：{}", song.title));
    } else {
        lines.push("当前曲目：无".to_string());
    }

    lines.push(String::new());
    if let Some(song_id) = app.current_track_song_id
        && let Some(content) = app.track_content_cache.get(&song_id)
    {
        let visible_height = if app.lyric_viewport.visible_height <= 1 {
            content.lyrics.len().max(1)
        } else {
            app.lyric_viewport.visible_height
        };
        let start = app
            .lyric_viewport
            .scroll_top
            .min(content.lyrics.len().saturating_sub(visible_height));
        let end = (start + visible_height).min(content.lyrics.len());
        let current_index = app.current_lyric_index_at(now);

        lines.extend(
            content.lyrics[start..end]
                .iter()
                .enumerate()
                .map(|(offset, lyric)| {
                    let actual_index = start + offset;
                    let prefix = if current_index == Some(actual_index) {
                        "[current]"
                    } else {
                        "         "
                    };
                    format!("{prefix} {} │", lyric.text)
                }),
        );
    } else if let Some(lyrics) = &app.current_track_lyrics {
        lines.extend(lyrics.lines().take(6).map(ToString::to_string));
    } else {
        lines.push("No lyrics available".to_string());
    }

    lines.push(String::new());
    // 兼容旧摘要字段；优先展示带加载态的封面状态。
    let cover_summary = app.current_cover_status_summary();
    lines.push(cover_summary);

    lines
}

/// 拆分详情区内的歌词区与封面区。
///
/// # 参数
/// - `area`：详情区内边矩形
/// - `cover_rows`：封面区期望高度
///
/// # 返回值
/// - `(Rect, Rect)`：`(歌词区, 封面区)`
pub fn split_lyrics_and_cover(area: Rect, cover_rows: u16) -> (Rect, Rect) {
    let cover_rows = cover_rows.clamp(3, area.height.saturating_sub(2).max(3));
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(cover_rows)])
        .split(area);
    (chunks[0], chunks[1])
}

/// 渲染“歌词 / 封面”详情面板（含 ASCII 色块或占位）。
///
/// # 参数
/// - `frame`：当前帧
/// - `app`：TUI 状态
/// - `area`：面板外框区域
/// - `theme`：主题
///
/// # 返回值
/// - `Option<Rect>`：若存在可叠加图形协议的封面内区则返回
pub fn render_detail_panel(
    frame: &mut Frame,
    app: &crate::tui::app::App,
    area: Rect,
    theme: crate::tui::theme::Theme,
) -> Option<Rect> {
    let block = Block::default()
        .borders(Borders::ALL)
        .title("歌词 / 封面")
        .border_style(theme.pane_border);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    // 封面高度随宽度收敛，避免挤掉歌词。
    let cover_rows = ((inner.width / 2).clamp(4, 12)).min(inner.height.saturating_sub(2).max(4));
    let (lyrics_area, cover_area) = split_lyrics_and_cover(inner, cover_rows);

    let lyric_text = render_detail_lines(app)
        .into_iter()
        // 摘要行会在封面区单独展示，这里去掉末尾封面摘要避免重复。
        .rev()
        .skip(1)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join("\n");
    frame.render_widget(Paragraph::new(lyric_text), lyrics_area);

    let cover_lines = crate::tui::cover::render_cover_lines(
        app.cover_cache.active_slot(),
        app.cover_protocol,
        cover_area.width,
        cover_area.height,
    );
    let summary = Line::from(app.current_cover_status_summary());
    let mut text_lines = vec![summary];
    text_lines.extend(cover_lines);
    frame.render_widget(Paragraph::new(Text::from(text_lines)), cover_area);

    // 仅在 Ready + 有原始图像时，允许 draw 后尝试图形协议叠加。
    match app.cover_cache.active_slot() {
        crate::tui::cover::CoverSlot::Ready(raster) if raster.image.is_some() => Some(cover_area),
        _ => None,
    }
}
