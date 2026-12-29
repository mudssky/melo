//! 基于 `iocraft 0.9` 的极简声明式 TUI 遥控器组件。

use std::time::Duration;

use iocraft::prelude::*;
use tokio::sync::mpsc;

use crate::tui::client::TuiClient;
use crate::tui::state::{RemoteTab, RemoteTuiState, format_mmss, render_progress_bar};

/// 后台异步指令（由按键事件触发，不阻塞渲染帧）。
#[derive(Debug, Clone)]
enum RemoteCommand {
    Toggle,
    Next,
    Prev,
    Volume(u8),
    ToggleMute(bool),
    PlayQueueIndex(usize),
    RemoveQueueIndex(usize),
    Search(String),
    EnqueueAndPlay(i64),
}

/// 声明式纯视图组件参数（支持脱离终端直接 `to_string()` 单测渲染）。
#[derive(Default, Props)]
pub struct RemoteViewProps {
    /// 待渲染的状态快照。
    pub state: RemoteTuiState,
}

/// 声明式遥控器纯视图组件：顶部正在播放与音频规格徽标 + 中部动态工作区（歌词/队列/搜歌）+ 紧凑快捷键底栏。
///
/// # 参数
/// - `props`：包含 `RemoteTuiState` 的渲染属性
///
/// # 返回值
/// - `impl Into<AnyElement<'static>>`：`iocraft` 元素树
#[component]
pub fn RemoteView(props: &RemoteViewProps) -> impl Into<AnyElement<'static>> {
    let state = &props.state;
    let playback_icon = match state.player.playback_state.as_str() {
        "playing" => "▶",
        "paused" => "⏸",
        _ => "■",
    };
    let title = state
        .player
        .current_song
        .as_ref()
        .map(|s| s.title.clone())
        .unwrap_or_else(|| "暂无播放曲目（按 / 搜歌或从队列选曲）".to_string());
    let pos_sec = state.player.position_seconds.unwrap_or(0.0);
    let dur_sec = state
        .player
        .current_song
        .as_ref()
        .and_then(|s| s.duration_seconds);
    let progress_line = format!(
        "{} {} {} / {}  |  Vol {}{}",
        playback_icon,
        render_progress_bar(pos_sec, dur_sec, 28),
        format_mmss(pos_sec),
        dur_sec
            .map(format_mmss)
            .unwrap_or_else(|| "--:--".to_string()),
        state.player.volume_percent,
        if state.player.muted { "% (Muted)" } else { "%" }
    );
    let badge = state.audio_spec_badge();
    let tab_bar = [RemoteTab::Lyrics, RemoteTab::Queue, RemoteTab::Search]
        .iter()
        .map(|tab| {
            if *tab == state.tab {
                format!("[{}]", tab.label())
            } else {
                format!(" {} ", tab.label())
            }
        })
        .collect::<Vec<_>>()
        .join("  ");

    let body_lines: Vec<(bool, String)> = match state.tab {
        RemoteTab::Lyrics => {
            let lines = state.visible_lyric_window(9);
            if lines.is_empty() {
                vec![(false, "当前曲目暂无内嵌歌词".to_string())]
            } else {
                lines
                    .into_iter()
                    .map(|(_, active, text)| {
                        let prefix = if active { "♪ " } else { "  " };
                        (active, format!("{prefix}{text}"))
                    })
                    .collect()
            }
        }
        RemoteTab::Queue => {
            if state.player.queue_preview.is_empty() {
                vec![(false, "播放队列为空（按 / 快速模糊搜歌切歌）".to_string())]
            } else {
                let start = state.queue_cursor.saturating_sub(4);
                let end = (start + 9).min(state.player.queue_preview.len());
                (start..end)
                    .map(|idx| {
                        let item_title = &state.player.queue_preview[idx];
                        let is_playing = state.player.queue_index == Some(idx);
                        let is_cursor = idx == state.queue_cursor;
                        let marker = match (is_cursor, is_playing) {
                            (true, true) => "▶>",
                            (true, false) => " >",
                            (false, true) => "▶ ",
                            (false, false) => "  ",
                        };
                        (
                            is_cursor || is_playing,
                            format!("{marker} {:02}. {item_title}", idx + 1),
                        )
                    })
                    .collect()
            }
        }
        RemoteTab::Search => {
            let mut rows = vec![(
                true,
                format!(
                    "搜索: {}{}",
                    state.search_query,
                    if state.search_input_active { "▌" } else { "" }
                ),
            )];
            let hits = state.filtered_search_hits();
            if hits.is_empty() {
                rows.push((
                    false,
                    "  无匹配曲目（输入关键词后回车筛选/切歌）".to_string(),
                ));
            } else {
                let start = state.search_cursor.saturating_sub(3);
                let end = (start + 8).min(hits.len());
                for (offset, hit) in hits[start..end].iter().enumerate() {
                    let idx = start + offset;
                    let selected = idx == state.search_cursor;
                    let cursor = if selected { " > " } else { "   " };
                    let artist = hit.artist.as_deref().unwrap_or("Unknown Artist");
                    rows.push((selected, format!("{cursor}{} — {artist}", hit.title)));
                }
            }
            rows
        }
    };

    let footer = if let Some(notice) = &state.notice {
        notice.clone()
    } else if state.show_footer_hints {
        "Space 播/停 · n/p 切歌 · +/- 音量 · m 静音 · Tab 歌词/队列/搜歌 · / 搜歌 · Enter 选播 · q 退出"
            .to_string()
    } else {
        "Melo v2 Remote".to_string()
    };

    element! {
        View(
            flex_direction: FlexDirection::Column,
            padding: 1,
            gap: 1,
        ) {
            View(
                flex_direction: FlexDirection::Column,
                border_style: BorderStyle::Round,
                border_color: Color::Cyan,
                padding_left: 1,
                padding_right: 1,
            ) {
                View(justify_content: JustifyContent::SpaceBetween) {
                    Text(content: title, weight: Weight::Bold, color: Color::White)
                    Text(content: badge, color: Color::Yellow)
                }
                Text(content: progress_line, color: Color::Cyan)
            }
            View(
                flex_direction: FlexDirection::Column,
                border_style: BorderStyle::Single,
                border_color: Color::DarkGrey,
                padding_left: 1,
                padding_right: 1,
                flex_grow: 1.0,
            ) {
                Text(content: tab_bar, weight: Weight::Bold, color: Color::Green)
                #(body_lines.into_iter().map(|(highlight, line)| {
                    if highlight {
                        element! { Text(content: line, weight: Weight::Bold, color: Color::Cyan) }
                    } else {
                        element! { Text(content: line, color: Color::Grey) }
                    }
                }))
            }
            Text(content: footer, color: Color::DarkGrey)
        }
    }
}

/// 交互式全屏遥控器组件属性。
#[derive(Default, Props)]
pub struct RemoteAppProps {
    /// daemon HTTP 基础地址。
    pub base_url: String,
    /// 可选启动提示。
    pub initial_notice: Option<String>,
    /// 是否显示底部快捷键提示。
    pub show_footer_hints: bool,
}

/// 基于 `iocraft` hooks 驱动的全屏遥控器根组件。
///
/// # 参数
/// - `hooks`：`iocraft` 组件生命周期 hooks
/// - `props`：连接参数与展示选项
///
/// # 返回值
/// - `impl Into<AnyElement<'static>>`：根元素树
#[component]
pub fn RemoteApp(mut hooks: Hooks, props: &RemoteAppProps) -> impl Into<AnyElement<'static>> {
    let system = hooks.use_context_mut::<SystemContext>();
    let mut should_exit = hooks.use_state(|| false);
    let mut state = hooks.use_state(|| RemoteTuiState {
        notice: props.initial_notice.clone(),
        show_footer_hints: props.show_footer_hints,
        ..RemoteTuiState::default()
    });

    let cmd_channel = hooks.use_state(|| {
        let (tx, rx) = mpsc::unbounded_channel::<RemoteCommand>();
        (tx, std::sync::Arc::new(tokio::sync::Mutex::new(Some(rx))))
    });

    let base_url = props.base_url.clone();
    let rx_holder = cmd_channel.read().1.clone();
    let mut poll_state = state;

    // 后台异步循环：同步 daemon 快照、音频引擎规格、歌词，并消费键盘发出的控制指令
    hooks.use_future(async move {
        let client = TuiClient::new(base_url);
        let mut rx = rx_holder.lock().await.take();
        let mut ticker = tokio::time::interval(Duration::from_millis(500));

        // 启动时先预拉一次曲库首页，方便按 `/` 立刻模糊过滤
        if let Ok(initial_hits) = client.search_library("").await {
            poll_state.write().search_hits = initial_hits;
        }

        loop {
            tokio::select! {
                _ = ticker.tick() => {
                    if let Ok(snap) = client.next_snapshot().await {
                        let song_id = snap.player.current_song.as_ref().map(|s| s.song_id);
                        let need_lyrics = {
                            let cur = poll_state.read();
                            song_id.is_some() && cur.lyrics_song_id != song_id
                        };
                        let audio = client.audio_status().await.ok();
                        let lyrics = if need_lyrics {
                            if let Some(id) = song_id {
                                client.song_lyrics(id).await.ok()
                            } else {
                                None
                            }
                        } else {
                            None
                        };

                        let mut w = poll_state.write();
                        w.player = snap.player;
                        if let Some(audio_status) = audio {
                            w.audio = audio_status;
                        }
                        if let Some((timed, plain)) = lyrics {
                            w.timed_lyrics = timed;
                            w.plain_lyrics = plain;
                            w.lyrics_song_id = song_id;
                        } else if song_id.is_none() {
                            w.timed_lyrics.clear();
                            w.plain_lyrics = None;
                            w.lyrics_song_id = None;
                        }
                        w.clamp_cursors();
                    }
                }
                maybe_cmd = async {
                    match rx.as_mut() {
                        Some(receiver) => receiver.recv().await,
                        None => std::future::pending().await,
                    }
                } => {
                    let Some(cmd) = maybe_cmd else {
                        break;
                    };
                    match cmd {
                        RemoteCommand::Toggle => {
                            if let Ok(player) = client.toggle().await {
                                poll_state.write().player = player;
                            }
                        }
                        RemoteCommand::Next => {
                            if let Ok(player) = client.next_track().await {
                                poll_state.write().player = player;
                            }
                        }
                        RemoteCommand::Prev => {
                            if let Ok(player) = client.prev_track().await {
                                poll_state.write().player = player;
                            }
                        }
                        RemoteCommand::Volume(v) => {
                            if let Ok(player) = client.set_volume(v).await {
                                poll_state.write().player = player;
                            }
                        }
                        RemoteCommand::ToggleMute(muted) => {
                            if let Ok(player) = client.toggle_mute(muted).await {
                                poll_state.write().player = player;
                            }
                        }
                        RemoteCommand::PlayQueueIndex(idx) => {
                            if let Ok(player) = client.play_queue_index(idx).await {
                                poll_state.write().player = player;
                            }
                        }
                        RemoteCommand::RemoveQueueIndex(idx) => {
                            if let Ok(player) = client.remove_queue_index(idx).await {
                                let mut w = poll_state.write();
                                w.player = player;
                                w.clamp_cursors();
                            }
                        }
                        RemoteCommand::Search(q) => {
                            if let Ok(hits) = client.search_library(&q).await {
                                let mut w = poll_state.write();
                                w.search_hits = hits;
                                w.search_cursor = 0;
                                w.clamp_cursors();
                            }
                        }
                        RemoteCommand::EnqueueAndPlay(song_id) => {
                            if let Ok(player) = client.enqueue_and_play(song_id).await {
                                let mut w = poll_state.write();
                                w.player = player;
                                w.tab = RemoteTab::Lyrics;
                                w.search_input_active = false;
                            }
                        }
                    }
                }
            }
        }
    });

    let tx = cmd_channel.read().0.clone();
    hooks.use_terminal_events(move |event| {
        let TerminalEvent::Key(KeyEvent {
            code,
            modifiers,
            kind,
            ..
        }) = event
        else {
            return;
        };
        if kind == KeyEventKind::Release {
            return;
        }

        if modifiers.contains(KeyModifiers::CONTROL) && matches!(code, KeyCode::Char('c')) {
            should_exit.set(true);
            return;
        }

        let in_search_input = state.read().search_input_active;
        if in_search_input {
            match code {
                KeyCode::Esc => {
                    state.write().search_input_active = false;
                }
                KeyCode::Backspace => {
                    let q = {
                        let mut w = state.write();
                        w.search_query.pop();
                        w.search_cursor = 0;
                        w.search_query.clone()
                    };
                    let _ = tx.send(RemoteCommand::Search(q));
                }
                KeyCode::Enter => {
                    let maybe_song_id = {
                        let r = state.read();
                        r.filtered_search_hits()
                            .get(r.search_cursor)
                            .map(|hit| hit.id)
                    };
                    if let Some(song_id) = maybe_song_id {
                        let _ = tx.send(RemoteCommand::EnqueueAndPlay(song_id));
                    } else {
                        state.write().search_input_active = false;
                    }
                }
                KeyCode::Down => {
                    let mut w = state.write();
                    let max_idx = w.filtered_search_hits().len().saturating_sub(1);
                    w.search_cursor = (w.search_cursor + 1).min(max_idx);
                }
                KeyCode::Up => {
                    let mut w = state.write();
                    w.search_cursor = w.search_cursor.saturating_sub(1);
                }
                KeyCode::Char(ch) => {
                    let q = {
                        let mut w = state.write();
                        w.search_query.push(ch);
                        w.search_cursor = 0;
                        w.search_query.clone()
                    };
                    let _ = tx.send(RemoteCommand::Search(q));
                }
                _ => {}
            }
            return;
        }

        match code {
            KeyCode::Char('q') | KeyCode::Esc => should_exit.set(true),
            KeyCode::Char(' ') => {
                let _ = tx.send(RemoteCommand::Toggle);
            }
            KeyCode::Char('n') => {
                let _ = tx.send(RemoteCommand::Next);
            }
            KeyCode::Char('p') => {
                let _ = tx.send(RemoteCommand::Prev);
            }
            KeyCode::Char('+') | KeyCode::Char('=') => {
                let next_vol = state
                    .read()
                    .player
                    .volume_percent
                    .saturating_add(5)
                    .min(100);
                let _ = tx.send(RemoteCommand::Volume(next_vol));
            }
            KeyCode::Char('-') => {
                let next_vol = state.read().player.volume_percent.saturating_sub(5);
                let _ = tx.send(RemoteCommand::Volume(next_vol));
            }
            KeyCode::Char('m') => {
                let muted = state.read().player.muted;
                let _ = tx.send(RemoteCommand::ToggleMute(muted));
            }
            KeyCode::Tab => {
                let mut w = state.write();
                w.tab = w.tab.next();
            }
            KeyCode::Char('/') => {
                let mut w = state.write();
                w.tab = RemoteTab::Search;
                w.search_input_active = true;
            }
            KeyCode::Down | KeyCode::Char('j') => {
                let mut w = state.write();
                match w.tab {
                    RemoteTab::Queue => {
                        let max_idx = w.player.queue_preview.len().saturating_sub(1);
                        w.queue_cursor = (w.queue_cursor + 1).min(max_idx);
                    }
                    RemoteTab::Search => {
                        let max_idx = w.filtered_search_hits().len().saturating_sub(1);
                        w.search_cursor = (w.search_cursor + 1).min(max_idx);
                    }
                    RemoteTab::Lyrics => {}
                }
            }
            KeyCode::Up | KeyCode::Char('k') => {
                let mut w = state.write();
                match w.tab {
                    RemoteTab::Queue => {
                        w.queue_cursor = w.queue_cursor.saturating_sub(1);
                    }
                    RemoteTab::Search => {
                        w.search_cursor = w.search_cursor.saturating_sub(1);
                    }
                    RemoteTab::Lyrics => {}
                }
            }
            KeyCode::Enter => {
                let tab = state.read().tab;
                match tab {
                    RemoteTab::Queue => {
                        let idx = state.read().queue_cursor;
                        if idx < state.read().player.queue_preview.len() {
                            let _ = tx.send(RemoteCommand::PlayQueueIndex(idx));
                        }
                    }
                    RemoteTab::Search => {
                        let maybe_id = {
                            let r = state.read();
                            r.filtered_search_hits()
                                .get(r.search_cursor)
                                .map(|hit| hit.id)
                        };
                        if let Some(song_id) = maybe_id {
                            let _ = tx.send(RemoteCommand::EnqueueAndPlay(song_id));
                        }
                    }
                    RemoteTab::Lyrics => {}
                }
            }
            KeyCode::Char('d') if state.read().tab == RemoteTab::Queue => {
                let idx = state.read().queue_cursor;
                if idx < state.read().player.queue_preview.len() {
                    let _ = tx.send(RemoteCommand::RemoveQueueIndex(idx));
                }
            }
            _ => {}
        }
    });

    if should_exit.get() {
        system.exit();
    }

    let snapshot = state.read().clone();
    element! {
        RemoteView(state: snapshot)
    }
}
