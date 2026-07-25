use std::io::IsTerminal;
use std::io::{self, Stdout};
use std::time::Duration;

use crossterm::event::{
    DisableMouseCapture, EnableMouseCapture, Event, KeyEventKind, MouseEventKind,
};
use crossterm::terminal::{EnterAlternateScreen, LeaveAlternateScreen};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::widgets::{Block, Borders, Clear, Paragraph};

use crate::core::error::{MeloError, MeloResult};

const PAGE_STEP: isize = 10;

pub(crate) enum RuntimeCommand {
    TogglePlayback,
    Next,
    Prev,
}

impl RuntimeCommand {
    /// 从稳定动作标识构造运行时命令。
    ///
    /// # 参数
    /// - `action`：稳定动作标识
    ///
    /// # 返回值
    /// - `Option<Self>`：可映射时返回对应运行时命令
    fn from_action(action: crate::tui::event::ActionId) -> Option<Self> {
        match action {
            crate::tui::event::ActionId::TogglePlayback => Some(Self::TogglePlayback),
            crate::tui::event::ActionId::Next => Some(Self::Next),
            crate::tui::event::ActionId::Prev => Some(Self::Prev),
            _ => None,
        }
    }

    /// 执行一个后台运行时命令。
    ///
    /// # 参数
    /// - `api_client`：daemon API 客户端
    ///
    /// # 返回值
    /// - `MeloResult<crate::core::model::player::PlayerSnapshot>`：命令执行后的播放器快照
    async fn execute(
        self,
        api_client: &crate::cli::client::ApiClient,
    ) -> MeloResult<crate::core::model::player::PlayerSnapshot> {
        match self {
            Self::TogglePlayback => api_client.post_json("/api/player/toggle").await,
            Self::Next => api_client.post_json("/api/player/next").await,
            Self::Prev => api_client.post_json("/api/player/prev").await,
        }
    }
}

/// TUI 启动时需要带入的上下文。
pub struct LaunchContext {
    /// 调用方 shell 的当前目录。
    pub launch_cwd: Option<String>,
    /// 启动来源标签。
    pub source_label: Option<String>,
    /// 一次性启动提示。
    pub startup_notice: Option<String>,
    /// 是否显示底部快捷键提示。
    pub footer_hints_enabled: bool,
}

/// 确认当前进程具备启动交互式 TUI 的终端条件。
///
/// # 参数
/// - `stdin_is_terminal`：标准输入是否连接到终端
/// - `stdout_is_terminal`：标准输出是否连接到终端
///
/// # 返回值
/// - `MeloResult<()>`：满足条件时返回 `Ok(())`
pub(crate) fn ensure_interactive_terminal(
    stdin_is_terminal: bool,
    stdout_is_terminal: bool,
) -> MeloResult<()> {
    if stdin_is_terminal && stdout_is_terminal {
        return Ok(());
    }

    Err(MeloError::Message(
        "interactive terminal required for TUI; run `melo`/`melo tui` in a real terminal, or use `melo status`".to_string(),
    ))
}

/// 计算下一个循环模式。
///
/// # 参数
/// - `current`：当前循环模式
///
/// # 返回值
/// - `&'static str`：下一个循环模式
pub(crate) fn next_repeat_mode(current: &str) -> &'static str {
    match current {
        "off" => "all",
        "all" => "one",
        _ => "off",
    }
}

/// 将一个运行时动作放入后台执行队列。
///
/// # 参数
/// - `app`：当前 TUI 状态
/// - `action`：待执行动作
/// - `tx`：后台运行时命令发送器
///
/// # 返回值
/// - 无
pub(crate) fn enqueue_runtime_command(
    app: &mut crate::tui::app::App,
    action: crate::tui::event::ActionId,
    tx: &tokio::sync::mpsc::UnboundedSender<RuntimeCommand>,
) {
    if let Some(command) = RuntimeCommand::from_action(action) {
        app.mark_pending_runtime_action(action);
        let _ = tx.send(command);
    }
}

/// 应用一份新的轻量运行时快照，并清理待确认动作。
///
/// # 参数
/// - `app`：当前 TUI 状态
/// - `runtime`：新的轻量运行时快照
///
/// # 返回值
/// - 无
fn apply_runtime_delta(
    app: &mut crate::tui::app::App,
    runtime: crate::core::model::playback_runtime::PlaybackRuntimeSnapshot,
) {
    app.clear_pending_runtime_action();
    let playlist_confirmed = app.pending_playlist_play().is_some_and(|pending| {
        runtime.current_song_id == Some(pending.target_song_id)
            && runtime.current_index == Some(pending.target_index)
            && runtime.playback_state == "playing"
    });
    app.apply_runtime_snapshot(runtime);
    if playlist_confirmed {
        app.clear_pending_playlist_play();
    }
}

/// 对测试暴露的运行时快照应用助手。
///
/// # 参数
/// - `app`：当前 TUI 状态
/// - `runtime`：新的轻量运行时快照
///
/// # 返回值
/// - 无
#[cfg(test)]
pub(crate) fn apply_runtime_delta_for_test(
    app: &mut crate::tui::app::App,
    runtime: crate::core::model::playback_runtime::PlaybackRuntimeSnapshot,
) {
    apply_runtime_delta(app, runtime);
}

/// 判断当前播放状态在退出 TUI 前是否需要显式停播。
///
/// # 参数
/// - `playback_state`：当前播放器状态文本
///
/// # 返回值
/// - `bool`：`true` 表示退出前需要请求 `/api/player/stop`
pub(crate) fn should_stop_on_tui_exit(playback_state: &str) -> bool {
    matches!(playback_state, "playing" | "paused" | "error")
}

/// 在退出 TUI 前，根据当前状态决定是否显式停播。
///
/// # 参数
/// - `app`：当前 TUI 状态
/// - `api_client`：daemon API 客户端
///
/// # 返回值
/// - `MeloResult<()>`：执行结果
async fn stop_playback_before_exit(
    app: &mut crate::tui::app::App,
    api_client: &crate::cli::client::ApiClient,
) -> MeloResult<()> {
    if should_stop_on_tui_exit(&app.player.playback_state) {
        app.apply_snapshot(api_client.post_json("/api/player/stop").await?);
    }
    Ok(())
}

/// 基于当前曲目快照生成封面摘要。
///
/// # 参数
/// - `current_track`：当前曲目聚合快照
///
/// # 返回值
/// - `String`：当前终端可显示的封面摘要
fn current_track_cover_summary(
    current_track: &crate::core::model::tui::CurrentTrackSnapshot,
) -> String {
    match current_track.artwork.as_ref() {
        Some(artwork) if artwork.source_kind == "sidecar" => format!(
            "封面来源：sidecar{}",
            artwork
                .source_path
                .as_ref()
                .map(|path| format!(" · {path}"))
                .unwrap_or_default()
        ),
        Some(artwork) if artwork.source_kind == "embedded" => "封面来自音频元数据".to_string(),
        Some(artwork) => format!("封面来源：{}", artwork.source_kind),
        None => "无封面".to_string(),
    }
}

/// 仅将低频首页快照里的浏览态与 fallback 内容写入本地状态。
///
/// # 参数
/// - `app`：当前 TUI 状态
/// - `snapshot`：最新首页聚合快照
///
/// # 返回值
/// - 无
fn apply_home_snapshot(
    app: &mut crate::tui::app::App,
    snapshot: crate::core::model::tui::TuiSnapshot,
) {
    let cover_summary = current_track_cover_summary(&snapshot.current_track);
    app.active_task = snapshot.active_task;
    app.apply_playlist_browser_snapshot(snapshot.playlist_browser);
    app.current_track_lyrics = snapshot.current_track.lyrics;
    app.current_track_cover_summary = Some(cover_summary);

    let selected_still_exists = app.selected_playlist_name.as_ref().is_some_and(|selected| {
        app.playlist_browser
            .visible_playlists
            .iter()
            .any(|playlist| &playlist.name == selected)
    });

    if !selected_still_exists {
        app.selected_playlist_name = app
            .playlist_browser
            .default_selected_playlist
            .clone()
            .or_else(|| {
                app.playlist_browser
                    .visible_playlists
                    .first()
                    .map(|playlist| playlist.name.clone())
            });
    }

    app.playlist_state.select(
        app.playlist_browser
            .visible_playlists
            .iter()
            .position(|playlist| Some(playlist.name.as_str()) == app.selected_playlist_name()),
    );
}

/// 按当前选中来源重新加载完整预览。
///
/// # 参数
/// - `app`：当前 TUI 状态
/// - `api_client`：daemon API 客户端
///
/// # 返回值
/// - `MeloResult<()>`：加载结果
async fn load_preview_for_selected(
    app: &mut crate::tui::app::App,
    api_client: &crate::cli::client::ApiClient,
) -> MeloResult<()> {
    let Some(selected) = app.selected_playlist_name().map(ToString::to_string) else {
        return Ok(());
    };

    app.set_playlist_preview_loading();
    match api_client.playlist_preview(&selected).await {
        Ok(preview) => app.set_playlist_preview(&preview),
        Err(err) => app.set_playlist_preview_error(err.to_string()),
    }

    Ok(())
}

/// 根据当前曲目内容请求封面异步加载（不阻塞按键路径）。
///
/// # 参数
/// - `app`：TUI 状态
/// - `cover_tx`：后台加载任务发送端
/// - `max_cols`：目标采样列数
/// - `max_half_rows`：目标半块行数
///
/// # 返回值
/// - 无
fn request_cover_for_current_song(
    app: &mut crate::tui::app::App,
    cover_tx: &tokio::sync::mpsc::UnboundedSender<crate::tui::cover::CoverLoadResult>,
    max_cols: u32,
    max_half_rows: u32,
) {
    let Some(song_id) = app.current_track_song_id else {
        app.set_cover_focus_song(None);
        return;
    };
    app.set_cover_focus_song(Some(song_id));

    if app.cover_cache.has_terminal_state(song_id) {
        return;
    }

    let artwork = app
        .track_content_cache
        .get(&song_id)
        .and_then(|content| content.artwork.clone());

    let Some(artwork) = artwork else {
        // track content 尚未就绪时保持 Idle，等待内容到达后再请求。
        return;
    };

    let Some(path) = crate::tui::cover::resolvable_cover_path(
        &artwork.source_kind,
        artwork.source_path.as_deref(),
    ) else {
        app.cover_cache.mark_missing(song_id);
        return;
    };

    app.cover_cache.mark_loading(song_id);
    let tx = cover_tx.clone();
    tokio::task::spawn_blocking(move || {
        let result = crate::tui::cover::load_cover_from_path(
            song_id,
            std::path::Path::new(&path),
            max_cols,
            max_half_rows,
        );
        let _ = tx.send(crate::tui::cover::CoverLoadResult {
            song_id,
            source_path: path,
            result,
        });
    });
}

/// 在当前歌曲发生变化或缓存缺失时拉取低频内容。
///
/// # 参数
/// - `app`：当前 TUI 状态
/// - `api_client`：daemon API 客户端
///
/// # 返回值
/// - `MeloResult<()>`：刷新结果
async fn refresh_track_content_for_current_song(
    app: &mut crate::tui::app::App,
    api_client: &crate::cli::client::ApiClient,
    cover_tx: Option<&tokio::sync::mpsc::UnboundedSender<crate::tui::cover::CoverLoadResult>>,
) -> MeloResult<()> {
    let Some(song_id) = app.current_track_song_id else {
        app.set_cover_focus_song(None);
        return Ok(());
    };
    app.set_cover_focus_song(Some(song_id));

    if let Some(content) = app.track_content_cache.get(&song_id) {
        app.current_track_cover_summary = content
            .artwork
            .as_ref()
            .map(|artwork| artwork.terminal_summary.clone());
        if let Some(tx) = cover_tx {
            request_cover_for_current_song(app, tx, 24, 12);
        }
        return Ok(());
    }

    match api_client.track_content(song_id).await {
        Ok(content) => {
            app.current_track_cover_summary = content
                .artwork
                .as_ref()
                .map(|artwork| artwork.terminal_summary.clone());
            app.cache_track_content(content);
            if let Some(tx) = cover_tx {
                request_cover_for_current_song(app, tx, 24, 12);
            }
        }
        Err(err) => {
            app.current_track_cover_summary = Some(format!("封面信息不可用: {err}"));
            app.cover_cache.mark_missing(song_id);
        }
    }

    Ok(())
}

/// 启动真实的 TUI 运行循环。
///
/// # 参数
/// - `base_url`：daemon HTTP 基地址
/// - `context`：启动上下文
///
/// # 返回值
/// - `MeloResult<()>`：运行结果
pub async fn start(base_url: String, context: LaunchContext) -> MeloResult<()> {
    ensure_interactive_terminal(
        std::io::stdin().is_terminal(),
        std::io::stdout().is_terminal(),
    )?;
    let settings = crate::core::config::settings::Settings::load().unwrap_or_default();
    let mouse_enabled = settings.tui.mouse_enabled;

    crossterm::terminal::enable_raw_mode().map_err(|err| MeloError::Message(err.to_string()))?;
    let mut stdout = io::stdout();
    if mouse_enabled {
        crossterm::execute!(stdout, EnterAlternateScreen, EnableMouseCapture)
            .map_err(|err| MeloError::Message(err.to_string()))?;
    } else {
        crossterm::execute!(stdout, EnterAlternateScreen)
            .map_err(|err| MeloError::Message(err.to_string()))?;
    }

    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend).map_err(|err| MeloError::Message(err.to_string()))?;

    let result = run_loop(&mut terminal, base_url, context).await;

    let _ = crossterm::terminal::disable_raw_mode();
    if mouse_enabled {
        let _ = crossterm::execute!(
            terminal.backend_mut(),
            LeaveAlternateScreen,
            DisableMouseCapture
        );
    } else {
        let _ = crossterm::execute!(terminal.backend_mut(), LeaveAlternateScreen);
    }
    let _ = terminal.show_cursor();
    result
}

/// 驱动 TUI 的主循环。
///
/// # 参数
/// - `terminal`：已初始化的终端
/// - `base_url`：daemon HTTP 基地址
/// - `context`：启动上下文
///
/// # 返回值
/// - `MeloResult<()>`：循环结果
async fn run_loop(
    terminal: &mut Terminal<CrosstermBackend<Stdout>>,
    base_url: String,
    context: LaunchContext,
) -> MeloResult<()> {
    let settings = crate::core::config::settings::Settings::load().unwrap_or_default();
    let renderer = crate::core::runtime_templates::RuntimeTemplateRenderer::default();
    let theme = crate::tui::theme::Theme::default();
    let mut keymap = crate::tui::keymap::Keymap::from_settings(&settings.tui.keymap)?;
    let mut click_tracker = crate::tui::mouse::ClickTracker::default();
    let api_client = crate::cli::client::ApiClient::new(base_url.clone());
    let client = crate::tui::client::TuiClient::new(base_url);
    let mut app = crate::tui::app::App::new_for_test();
    app.cover_protocol = crate::tui::cover::detect_cover_protocol();
    let (cover_tx, mut cover_rx) =
        tokio::sync::mpsc::unbounded_channel::<crate::tui::cover::CoverLoadResult>();
    let bootstrap = client.bootstrap(&api_client).await?;
    app.apply_runtime_snapshot(bootstrap.runtime);
    let home = api_client.tui_home().await?;
    app.apply_snapshot(home.player.clone());
    apply_home_snapshot(&mut app, home);
    load_preview_for_selected(&mut app, &api_client).await?;
    refresh_track_content_for_current_song(&mut app, &api_client, Some(&cover_tx)).await?;
    app.footer_hints_enabled = context.footer_hints_enabled;
    app.startup_notice = context.startup_notice;
    if let Some(launch_cwd) = context.launch_cwd {
        app.set_launch_cwd(launch_cwd);
    }
    if let Some(source_label) = context.source_label {
        app.set_source_label(source_label);
    }

    let mut runtime_stream = client.runtime_connect().await?;
    let (home_tx, mut home_rx) = tokio::sync::mpsc::unbounded_channel();
    let (runtime_tx, mut runtime_rx) = tokio::sync::mpsc::unbounded_channel();
    let (command_tx, mut command_rx) = tokio::sync::mpsc::unbounded_channel::<RuntimeCommand>();
    let (result_tx, mut result_rx) = tokio::sync::mpsc::unbounded_channel::<
        MeloResult<crate::core::model::player::PlayerSnapshot>,
    >();
    tokio::spawn({
        let api_client = api_client.clone();
        let client = client.clone();
        async move {
            loop {
                if let Ok(snapshot) = client.refresh_home(&api_client).await
                    && home_tx.send(snapshot).is_err()
                {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(750)).await;
            }
        }
    });
    tokio::spawn(async move {
        while let Ok(runtime) = runtime_stream
            .next_json::<crate::core::model::playback_runtime::PlaybackRuntimeSnapshot>()
            .await
        {
            if runtime_tx.send(runtime).is_err() {
                break;
            }
        }
    });
    tokio::spawn({
        let api_client = api_client.clone();
        async move {
            while let Some(command) = command_rx.recv().await {
                let result = command.execute(&api_client).await;
                if result_tx.send(result).is_err() {
                    break;
                }
            }
        }
    });

    loop {
        app.tick_lyrics(std::time::Instant::now());
        while let Ok(snapshot) = home_rx.try_recv() {
            apply_home_snapshot(&mut app, snapshot);
            if app.preview_reload_needed() && !app.preview_loading {
                load_preview_for_selected(&mut app, &api_client).await?;
            }
        }
        while let Ok(runtime) = runtime_rx.try_recv() {
            let previous_song_id = app.current_track_song_id;
            apply_runtime_delta(&mut app, runtime);
            if previous_song_id != app.current_track_song_id {
                refresh_track_content_for_current_song(&mut app, &api_client, Some(&cover_tx))
                    .await?;
            }
        }
        while let Ok(result) = result_rx.try_recv() {
            app.clear_pending_runtime_action();
            match result {
                Ok(snapshot) => app.apply_snapshot(snapshot),
                Err(err) => {
                    app.player.last_error = Some(crate::core::model::player::PlayerErrorInfo {
                        code: "runtime_command_failed".to_string(),
                        message: err.to_string(),
                    });
                }
            }
        }
        // 封面后台解码结果：只 try_recv，不阻塞输入。
        while let Ok(cover_result) = cover_rx.try_recv() {
            app.apply_cover_load_result(cover_result);
        }
        // 若 track content 已到但封面仍 Idle，补一次请求。
        request_cover_for_current_song(&mut app, &cover_tx, 24, 12);

        // 进入视图时懒加载远端数据。
        ensure_view_data_loaded(&mut app, &api_client).await?;

        let mut cover_graphics_area = None;
        let cover_protocol = app.cover_protocol;
        let cover_image = match app.cover_cache.active_slot() {
            crate::tui::cover::CoverSlot::Ready(raster) => raster.image.clone(),
            _ => None,
        };
        terminal
            .draw(|frame| {
                let layout = app.layout(frame.area());
                let status_lines = crate::tui::ui::playlist::render_status_lines(&app).join("\n");

                if let Some(task_area) = layout.task_bar
                    && let Some(text) =
                        app.task_bar_text(&renderer, &settings, task_area.width as usize)
                {
                    frame.render_widget(Paragraph::new(text), task_area);
                }

                match app.active_view {
                    crate::tui::view::ViewKind::Playlists => {
                        let preview_lines =
                            crate::tui::ui::playlist::render_preview_lines(&app).join("\n");
                        let preview_border_style =
                            if app.focus == crate::tui::app::FocusArea::PlaylistPreview {
                                theme.focused_border
                            } else {
                                theme.pane_border
                            };

                        crate::tui::ui::playlist::render_playlist_widget(
                            frame,
                            layout.sidebar,
                            &mut app,
                            theme,
                        );
                        frame.render_widget(
                            Paragraph::new(status_lines).block(
                                Block::default()
                                    .borders(Borders::ALL)
                                    .title("当前播放来源")
                                    .border_style(theme.pane_border),
                            ),
                            layout.content_header,
                        );
                        frame.render_widget(
                            Paragraph::new(preview_lines).block(
                                Block::default()
                                    .borders(Borders::ALL)
                                    .title("当前歌单")
                                    .border_style(preview_border_style),
                            ),
                            layout.content_tracks,
                        );
                        cover_graphics_area = crate::tui::ui::details::render_detail_panel(
                            frame,
                            &app,
                            layout.content_detail,
                            theme,
                        );
                    }
                    other => {
                        crate::tui::view::render_view_nav(frame, layout.sidebar, &app, theme);
                        if other != crate::tui::view::ViewKind::Search {
                            frame.render_widget(
                                Paragraph::new(status_lines).block(
                                    Block::default()
                                        .borders(Borders::ALL)
                                        .title(format!("View · {}", other.title()))
                                        .border_style(theme.pane_border),
                                ),
                                layout.content_header,
                            );
                        }
                        crate::tui::view::render_active_view(frame, &mut app, layout, theme);
                    }
                }

                frame.render_widget(
                    Paragraph::new(format!(
                        "{} | {}",
                        crate::tui::ui::playbar::playback_label_at(
                            &app,
                            std::time::Instant::now(),
                        ),
                        app.footer_status()
                    ))
                    .block(Block::default().borders(Borders::ALL).title("Status")),
                    layout.playbar,
                );

                if app.show_help || app.active_view == crate::tui::view::ViewKind::Help {
                    let popup_area = crate::tui::ui::popup::centered_area(frame.area());
                    frame.render_widget(Clear, popup_area);
                    let config_locale = crate::core::config::settings::Settings::load()
                        .ok()
                        .and_then(|settings| settings.cli.locale);
                    let catalog = crate::core::i18n::catalog_from_config(config_locale.as_deref());
                    frame.render_widget(
                        Paragraph::new(
                            crate::tui::ui::popup::help_lines_for(&keymap, &catalog).join("\n"),
                        )
                        .block(Block::default().borders(Borders::ALL).title("Help")),
                        popup_area,
                    );
                }
            })
            .map_err(|err| MeloError::Message(err.to_string()))?;

        // 图形协议叠加：在 ratatui 帧提交后再画，失败则保留帧内 ASCII 色块。
        if let (Some(area), Some(image)) = (cover_graphics_area, cover_image.as_ref()) {
            let _ = crate::tui::cover::paint_cover_graphics(
                cover_protocol,
                image,
                area.x,
                area.y.saturating_add(1),
                area.width,
                area.height.saturating_sub(1),
            );
        }

        if crossterm::event::poll(Duration::from_millis(50))
            .map_err(|err| MeloError::Message(err.to_string()))?
        {
            let event =
                crossterm::event::read().map_err(|err| MeloError::Message(err.to_string()))?;
            match event {
                Event::Key(key) if key.kind == KeyEventKind::Press => {
                    // Search 输入态：字符直接进 query，不走 keymap。
                    if app.active_view == crate::tui::view::ViewKind::Search
                        && app.focus == crate::tui::app::FocusArea::SearchInput
                        && !app.show_help
                    {
                        if let Some(action) = app.handle_key(key) {
                            match action {
                                crate::tui::event::Action::SubmitSearch => {
                                    submit_search(&mut app, &api_client).await?;
                                }
                                crate::tui::event::Action::Quit => {
                                    stop_playback_before_exit(&mut app, &api_client).await?;
                                    break;
                                }
                                crate::tui::event::Action::OpenHelp => {}
                                _ => {}
                            }
                        }
                        continue;
                    }

                    match keymap.resolve_key(key, std::time::Instant::now()) {
                        crate::tui::keymap::Resolution::Matched(action) => {
                            if handle_key_action(&mut app, action, &api_client, &command_tx).await?
                            {
                                break;
                            }
                        }
                        crate::tui::keymap::Resolution::Pending => {}
                        crate::tui::keymap::Resolution::NoMatch => {
                            // 数字键切视图、/ 打开搜索：不改 keymap 核心，走旁路。
                            if let Some(action) = app.handle_key(key) {
                                match action {
                                    crate::tui::event::Action::SelectView(_)
                                    | crate::tui::event::Action::OpenSearch => {
                                        ensure_view_data_loaded(&mut app, &api_client).await?;
                                    }
                                    crate::tui::event::Action::SubmitSearch => {
                                        submit_search(&mut app, &api_client).await?;
                                    }
                                    crate::tui::event::Action::Quit => {
                                        stop_playback_before_exit(&mut app, &api_client).await?;
                                        break;
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                }
                Event::Mouse(mouse) if settings.tui.mouse_enabled && !app.show_help => {
                    let area = terminal
                        .size()
                        .map_err(|err| MeloError::Message(err.to_string()))?;
                    let layout = app.layout(area.into());
                    match mouse.kind {
                        MouseEventKind::Down(_) => {
                            let target =
                                hit_test_mouse_target(layout, &app, mouse.column, mouse.row);
                            if target == crate::tui::mouse::MouseTarget::DetailPanel {
                                app.resume_lyric_follow(std::time::Instant::now());
                                continue;
                            }
                            if target == crate::tui::mouse::MouseTarget::None {
                                continue;
                            }

                            match click_tracker.classify(target, std::time::Instant::now()) {
                                crate::tui::mouse::ClickKind::Single => {
                                    apply_mouse_selection(&mut app, target, &api_client).await?;
                                }
                                crate::tui::mouse::ClickKind::Double => {
                                    apply_mouse_selection(&mut app, target, &api_client).await?;
                                    if let Some(intent) =
                                        app.handle_action(crate::tui::event::ActionId::Activate)
                                    {
                                        dispatch_intent(&mut app, intent, &api_client).await?;
                                    }
                                }
                            }
                        }
                        MouseEventKind::ScrollUp => {
                            let target =
                                hit_test_mouse_target(layout, &app, mouse.column, mouse.row);
                            let intent = match target {
                                crate::tui::mouse::MouseTarget::PreviewRow(_) => {
                                    crate::tui::event::Intent::ScrollPreview(-1)
                                }
                                crate::tui::mouse::MouseTarget::PlaylistRow(_) => {
                                    crate::tui::event::Intent::ScrollPlaylist(-1)
                                }
                                crate::tui::mouse::MouseTarget::DetailPanel => {
                                    app.scroll_lyrics(-1, std::time::Instant::now());
                                    continue;
                                }
                                crate::tui::mouse::MouseTarget::None => match app.focus {
                                    crate::tui::app::FocusArea::PlaylistPreview => {
                                        crate::tui::event::Intent::ScrollPreview(-1)
                                    }
                                    crate::tui::app::FocusArea::PlaylistList => {
                                        crate::tui::event::Intent::ScrollPlaylist(-1)
                                    }
                                    _ => crate::tui::event::Intent::ScrollPreview(-1),
                                },
                            };
                            dispatch_intent(&mut app, intent, &api_client).await?;
                        }
                        MouseEventKind::ScrollDown => {
                            let target =
                                hit_test_mouse_target(layout, &app, mouse.column, mouse.row);
                            let intent = match target {
                                crate::tui::mouse::MouseTarget::PreviewRow(_) => {
                                    crate::tui::event::Intent::ScrollPreview(1)
                                }
                                crate::tui::mouse::MouseTarget::PlaylistRow(_) => {
                                    crate::tui::event::Intent::ScrollPlaylist(1)
                                }
                                crate::tui::mouse::MouseTarget::DetailPanel => {
                                    app.scroll_lyrics(1, std::time::Instant::now());
                                    continue;
                                }
                                crate::tui::mouse::MouseTarget::None => match app.focus {
                                    crate::tui::app::FocusArea::PlaylistPreview => {
                                        crate::tui::event::Intent::ScrollPreview(1)
                                    }
                                    crate::tui::app::FocusArea::PlaylistList => {
                                        crate::tui::event::Intent::ScrollPlaylist(1)
                                    }
                                    _ => crate::tui::event::Intent::ScrollPreview(1),
                                },
                            };
                            dispatch_intent(&mut app, intent, &api_client).await?;
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }

    Ok(())
}

/// 处理一个来自 keymap 的动作。
///
/// # 参数
/// - `app`：当前 TUI 状态
/// - `action`：命中的动作
/// - `api_client`：daemon API 客户端
///
/// # 返回值
/// - `MeloResult<bool>`：返回 `true` 表示应退出主循环
async fn handle_key_action(
    app: &mut crate::tui::app::App,
    action: crate::tui::event::ActionId,
    api_client: &crate::cli::client::ApiClient,
    command_tx: &tokio::sync::mpsc::UnboundedSender<RuntimeCommand>,
) -> MeloResult<bool> {
    if app.show_help
        && !matches!(
            action,
            crate::tui::event::ActionId::OpenHelp
                | crate::tui::event::ActionId::Quit
                | crate::tui::event::ActionId::FocusPrev
                | crate::tui::event::ActionId::SelectView(_)
        )
    {
        return Ok(false);
    }

    match action {
        crate::tui::event::ActionId::OpenHelp => {
            app.show_help = !app.show_help;
            if app.show_help {
                app.active_view = crate::tui::view::ViewKind::Help;
            }
            Ok(false)
        }
        crate::tui::event::ActionId::Quit => {
            if app.show_help {
                app.show_help = false;
                Ok(false)
            } else {
                stop_playback_before_exit(app, api_client).await?;
                Ok(true)
            }
        }
        crate::tui::event::ActionId::MoveUp => {
            handle_list_navigation(app, -1, api_client).await?;
            Ok(false)
        }
        crate::tui::event::ActionId::MoveDown => {
            handle_list_navigation(app, 1, api_client).await?;
            Ok(false)
        }
        crate::tui::event::ActionId::JumpTop => {
            if let Some(action) = app.jump_current_list_edge(false)
                && action == crate::tui::event::Action::LoadSelectedPlaylistPreview
            {
                dispatch_intent(
                    app,
                    crate::tui::event::Intent::Action(crate::tui::event::ActionId::LoadPreview),
                    api_client,
                )
                .await?;
            }
            Ok(false)
        }
        crate::tui::event::ActionId::JumpBottom => {
            if let Some(action) = app.jump_current_list_edge(true)
                && action == crate::tui::event::Action::LoadSelectedPlaylistPreview
            {
                dispatch_intent(
                    app,
                    crate::tui::event::Intent::Action(crate::tui::event::ActionId::LoadPreview),
                    api_client,
                )
                .await?;
            }
            Ok(false)
        }
        crate::tui::event::ActionId::PageUp => {
            handle_list_navigation(app, -PAGE_STEP, api_client).await?;
            Ok(false)
        }
        crate::tui::event::ActionId::PageDown => {
            handle_list_navigation(app, PAGE_STEP, api_client).await?;
            maybe_load_more_songs(app, api_client).await?;
            Ok(false)
        }
        crate::tui::event::ActionId::FocusNext
        | crate::tui::event::ActionId::FocusPrev
        | crate::tui::event::ActionId::OpenSearch
        | crate::tui::event::ActionId::SelectView(_) => {
            let _ = app.handle_action(action);
            ensure_view_data_loaded(app, api_client).await?;
            Ok(false)
        }
        crate::tui::event::ActionId::Activate => {
            if let Some(intent) = app.handle_action(action) {
                match intent {
                    crate::tui::event::Intent::Action(
                        crate::tui::event::ActionId::SubmitSearch,
                    ) => {
                        submit_search(app, api_client).await?;
                    }
                    other => dispatch_intent(app, other, api_client).await?,
                }
            } else {
                activate_current_view_item(app, api_client).await?;
            }
            Ok(false)
        }
        crate::tui::event::ActionId::SubmitSearch => {
            submit_search(app, api_client).await?;
            Ok(false)
        }
        crate::tui::event::ActionId::CycleRepeatMode
        | crate::tui::event::ActionId::ToggleShuffle
        | crate::tui::event::ActionId::LoadPreview
        | crate::tui::event::ActionId::PlaySelection
        | crate::tui::event::ActionId::PlayPreviewSelection => {
            dispatch_intent(app, crate::tui::event::Intent::Action(action), api_client).await?;
            Ok(false)
        }
        crate::tui::event::ActionId::Next
        | crate::tui::event::ActionId::Prev
        | crate::tui::event::ActionId::TogglePlayback => {
            enqueue_runtime_command(app, action, command_tx);
            Ok(false)
        }
    }
}

/// 统一列表导航，并在 Artists/Albums 选择变化时拉联动歌曲。
///
/// # 参数
/// - `app`：TUI 状态
/// - `delta`：偏移
/// - `api_client`：API 客户端
///
/// # 返回值
/// - `MeloResult<()>`：导航与联动结果
async fn handle_list_navigation(
    app: &mut crate::tui::app::App,
    delta: isize,
    api_client: &crate::cli::client::ApiClient,
) -> MeloResult<()> {
    let before_artist = app.artists_state.selected;
    let before_album = app.albums_state.selected;
    if let Some(action) = app.navigate_current_list(delta)
        && action == crate::tui::event::Action::LoadSelectedPlaylistPreview
    {
        dispatch_intent(
            app,
            crate::tui::event::Intent::Action(crate::tui::event::ActionId::LoadPreview),
            api_client,
        )
        .await?;
    }
    if app.active_view == crate::tui::view::ViewKind::Artists
        && app.focus == crate::tui::app::FocusArea::ViewPrimary
        && app.artists_state.selected != before_artist
    {
        load_artist_songs(app, api_client).await?;
    }
    if app.active_view == crate::tui::view::ViewKind::Albums
        && app.focus == crate::tui::app::FocusArea::ViewPrimary
        && app.albums_state.selected != before_album
    {
        load_album_songs(app, api_client).await?;
    }
    if app.active_view == crate::tui::view::ViewKind::Songs {
        maybe_load_more_songs(app, api_client).await?;
    }
    Ok(())
}

/// 按偏移量移动左侧歌单选择。
///
/// # 参数
/// - `app`：当前 TUI 状态
/// - `delta`：选择偏移量
///
/// # 返回值
/// - `Option<crate::tui::event::Intent>`：选择变化时触发的后续意图
fn move_playlist_selection(
    app: &mut crate::tui::app::App,
    delta: isize,
) -> Option<crate::tui::event::Intent> {
    if app.playlist_browser.visible_playlists.is_empty() {
        return None;
    }

    let current_index = app
        .selected_playlist_name()
        .and_then(|selected| {
            app.playlist_browser
                .visible_playlists
                .iter()
                .position(|playlist| playlist.name == selected)
        })
        .unwrap_or(0);
    let next_index = if delta.is_negative() {
        current_index.saturating_sub(delta.unsigned_abs())
    } else {
        (current_index + delta as usize).min(app.playlist_browser.visible_playlists.len() - 1)
    };

    app.select_playlist_index(next_index)
}

/// 按偏移量移动右侧预览选择。
///
/// # 参数
/// - `app`：当前 TUI 状态
/// - `delta`：选择偏移量
///
/// # 返回值
/// - 无
fn move_preview_selection(app: &mut crate::tui::app::App, delta: isize) {
    if app.preview_titles.is_empty() {
        return;
    }

    let current = app.selected_preview_index();
    let next = if delta.is_negative() {
        current.saturating_sub(delta.unsigned_abs())
    } else {
        (current + delta as usize).min(app.preview_titles.len() - 1)
    };
    app.select_preview_index(next);
}

/// 执行一个归一化后的输入意图。
///
/// # 参数
/// - `app`：当前 TUI 状态
/// - `intent`：待执行的意图
/// - `api_client`：daemon API 客户端
///
/// # 返回值
/// - `MeloResult<()>`：执行结果
async fn dispatch_intent(
    app: &mut crate::tui::app::App,
    intent: crate::tui::event::Intent,
    api_client: &crate::cli::client::ApiClient,
) -> crate::core::error::MeloResult<()> {
    let mut pending = Some(intent);
    while let Some(current) = pending.take() {
        match current {
            crate::tui::event::Intent::Action(crate::tui::event::ActionId::LoadPreview) => {
                if let Some(name) = app.selected_playlist_name().map(ToString::to_string) {
                    app.set_playlist_preview_loading();
                    match api_client.playlist_preview(&name).await {
                        Ok(preview) => app.set_playlist_preview(&preview),
                        Err(err) => app.set_playlist_preview_error(err.to_string()),
                    }
                }
            }
            crate::tui::event::Intent::Action(crate::tui::event::ActionId::PlaySelection) => {
                if let Some(name) = app.selected_playlist_name().map(ToString::to_string) {
                    let ack = api_client.playlist_play_command(&name, 0).await?;
                    app.mark_pending_playlist_play(
                        ack.source_name,
                        ack.target_song_id,
                        ack.target_index,
                    );
                }
            }
            crate::tui::event::Intent::Action(
                crate::tui::event::ActionId::PlayPreviewSelection,
            ) => {
                if let Some(name) = app.selected_playlist_name().map(ToString::to_string) {
                    let ack = api_client
                        .playlist_play_command(&name, app.selected_preview_index())
                        .await?;
                    app.mark_pending_playlist_play(
                        ack.source_name,
                        ack.target_song_id,
                        ack.target_index,
                    );
                }
            }
            crate::tui::event::Intent::Action(crate::tui::event::ActionId::TogglePlayback) => {
                app.apply_snapshot(api_client.post_json("/api/player/toggle").await?);
            }
            crate::tui::event::Intent::Action(crate::tui::event::ActionId::Next) => {
                app.apply_snapshot(api_client.post_json("/api/player/next").await?);
            }
            crate::tui::event::Intent::Action(crate::tui::event::ActionId::Prev) => {
                app.apply_snapshot(api_client.post_json("/api/player/prev").await?);
            }
            crate::tui::event::Intent::Action(crate::tui::event::ActionId::CycleRepeatMode) => {
                app.apply_snapshot(
                    api_client
                        .player_mode_repeat(next_repeat_mode(&app.player.repeat_mode))
                        .await?,
                );
            }
            crate::tui::event::Intent::Action(crate::tui::event::ActionId::ToggleShuffle) => {
                app.apply_snapshot(
                    api_client
                        .player_mode_shuffle(!app.player.shuffle_enabled)
                        .await?,
                );
            }
            crate::tui::event::Intent::ScrollPlaylist(delta) => {
                pending = move_playlist_selection(app, delta);
            }
            crate::tui::event::Intent::ScrollPreview(delta) => {
                move_preview_selection(app, delta);
            }
            crate::tui::event::Intent::SelectPlaylist { index, .. } => {
                pending = app.select_playlist_index(index);
            }
            crate::tui::event::Intent::SelectPreview { index, .. } => {
                app.select_preview_index(index);
            }
            crate::tui::event::Intent::Action(_) => {}
        }
    }

    Ok(())
}

/// 根据布局和鼠标坐标命中交互目标。
///
/// # 参数
/// - `layout`：当前页面布局
/// - `app`：当前 TUI 状态
/// - `column`：鼠标列坐标
/// - `row`：鼠标行坐标
///
/// # 返回值
/// - `crate::tui::mouse::MouseTarget`：命中的交互目标
fn hit_test_mouse_target(
    layout: crate::tui::ui::layout::AppLayout,
    app: &crate::tui::app::App,
    column: u16,
    row: u16,
) -> crate::tui::mouse::MouseTarget {
    if rect_contains(layout.sidebar, column, row)
        && let Some(index) = crate::tui::ui::playlist::playlist_index_at(
            layout.sidebar,
            row,
            app.playlist_browser.visible_playlists.len(),
        )
    {
        return crate::tui::mouse::MouseTarget::PlaylistRow(index);
    }

    if rect_contains(layout.content_tracks, column, row)
        && let Some(index) = crate::tui::ui::playlist::preview_index_at(
            layout.content_tracks,
            row,
            app.preview_titles.len(),
        )
    {
        return crate::tui::mouse::MouseTarget::PreviewRow(index);
    }

    if rect_contains(layout.content_detail, column, row) {
        return crate::tui::mouse::MouseTarget::DetailPanel;
    }

    crate::tui::mouse::MouseTarget::None
}

/// 根据鼠标点击先更新本地选择。
///
/// # 参数
/// - `app`：当前 TUI 状态
/// - `target`：点击命中的目标
/// - `api_client`：daemon API 客户端
///
/// # 返回值
/// - `MeloResult<()>`：处理结果
async fn apply_mouse_selection(
    app: &mut crate::tui::app::App,
    target: crate::tui::mouse::MouseTarget,
    api_client: &crate::cli::client::ApiClient,
) -> crate::core::error::MeloResult<()> {
    match target {
        crate::tui::mouse::MouseTarget::PlaylistRow(index) => {
            if let Some(intent) = app.select_playlist_index(index) {
                dispatch_intent(app, intent, api_client).await?;
            }
        }
        crate::tui::mouse::MouseTarget::PreviewRow(index) => {
            app.select_preview_index(index);
        }
        crate::tui::mouse::MouseTarget::DetailPanel => {
            app.resume_lyric_follow(std::time::Instant::now());
        }
        crate::tui::mouse::MouseTarget::None => {}
    }

    Ok(())
}

/// 判断坐标是否位于指定矩形内。
///
/// # 参数
/// - `area`：目标矩形
/// - `column`：列坐标
/// - `row`：行坐标
///
/// # 返回值
/// - `bool`：是否命中
fn rect_contains(area: ratatui::layout::Rect, column: u16, row: u16) -> bool {
    column >= area.x
        && column < area.x.saturating_add(area.width)
        && row >= area.y
        && row < area.y.saturating_add(area.height)
}

/// 确保当前视图所需数据已懒加载。
///
/// # 参数
/// - `app`：TUI 状态
/// - `api_client`：API 客户端
///
/// # 返回值
/// - `MeloResult<()>`：加载结果
async fn ensure_view_data_loaded(
    app: &mut crate::tui::app::App,
    api_client: &crate::cli::client::ApiClient,
) -> MeloResult<()> {
    match app.active_view {
        crate::tui::view::ViewKind::Songs if app.songs_state.needs_initial_load() => {
            load_songs_page(app, api_client, false).await?;
        }
        crate::tui::view::ViewKind::Artists if app.artists_state.needs_initial_load() => {
            load_artists(app, api_client).await?;
        }
        crate::tui::view::ViewKind::Albums if app.albums_state.needs_initial_load() => {
            load_albums(app, api_client).await?;
        }
        crate::tui::view::ViewKind::Settings if app.settings_state.needs_initial_load() => {
            load_settings(app, api_client).await?;
        }
        crate::tui::view::ViewKind::Queue => {
            app.queue_state.clamp_to_len(app.queue_titles.len());
        }
        _ => {}
    }
    Ok(())
}

/// 拉取 Songs 分页（首屏或追加）。
///
/// # 参数
/// - `app`：TUI 状态
/// - `api_client`：API 客户端
/// - `append`：是否追加下一页
///
/// # 返回值
/// - `MeloResult<()>`：加载结果
async fn load_songs_page(
    app: &mut crate::tui::app::App,
    api_client: &crate::cli::client::ApiClient,
    append: bool,
) -> MeloResult<()> {
    if app.songs_state.loading {
        return Ok(());
    }
    let offset = if append { app.songs_state.offset } else { 0 };
    let limit = app.songs_state.limit;
    app.songs_state.mark_loading();
    match crate::tui::view::fetch::fetch_songs(api_client.base_url(), limit, offset).await {
        Ok(page) => {
            let rows = crate::tui::view::fetch::song_rows(page.items);
            app.songs_state
                .apply_page(rows, page.total, page.offset, append);
        }
        Err(err) => app.songs_state.mark_error(err.to_string()),
    }
    Ok(())
}

/// 接近末尾时自动加载下一页 Songs。
///
/// # 参数
/// - `app`：TUI 状态
/// - `api_client`：API 客户端
///
/// # 返回值
/// - `MeloResult<()>`：加载结果
async fn maybe_load_more_songs(
    app: &mut crate::tui::app::App,
    api_client: &crate::cli::client::ApiClient,
) -> MeloResult<()> {
    if app.songs_state.should_load_more() {
        load_songs_page(app, api_client, true).await?;
    }
    Ok(())
}

/// 拉取 Artists 列表并加载首个联动歌曲。
///
/// # 参数
/// - `app`：TUI 状态
/// - `api_client`：API 客户端
///
/// # 返回值
/// - `MeloResult<()>`：加载结果
async fn load_artists(
    app: &mut crate::tui::app::App,
    api_client: &crate::cli::client::ApiClient,
) -> MeloResult<()> {
    app.artists_state.mark_loading();
    match crate::tui::view::fetch::fetch_artists(api_client.base_url()).await {
        Ok(items) => {
            app.artists_state.apply_items(items);
            load_artist_songs(app, api_client).await?;
        }
        Err(err) => app.artists_state.mark_error(err.to_string()),
    }
    Ok(())
}

/// 拉取当前选中艺术家的歌曲。
///
/// # 参数
/// - `app`：TUI 状态
/// - `api_client`：API 客户端
///
/// # 返回值
/// - `MeloResult<()>`：加载结果
async fn load_artist_songs(
    app: &mut crate::tui::app::App,
    api_client: &crate::cli::client::ApiClient,
) -> MeloResult<()> {
    let Some(artist) = app
        .artists_state
        .selected_artist()
        .map(|item| item.name.clone())
    else {
        return Ok(());
    };
    app.artists_state.mark_songs_loading();
    let query = format!("artist:{artist}");
    match crate::tui::view::fetch::fetch_search(api_client.base_url(), &query, 100, 0).await {
        Ok(page) => {
            app.artists_state
                .apply_songs(crate::tui::view::fetch::song_rows(page.items));
        }
        Err(err) => {
            app.artists_state.songs_loading = false;
            app.artists_state.error = Some(err.to_string());
        }
    }
    Ok(())
}

/// 拉取 Albums 列表并加载首个联动歌曲。
///
/// # 参数
/// - `app`：TUI 状态
/// - `api_client`：API 客户端
///
/// # 返回值
/// - `MeloResult<()>`：加载结果
async fn load_albums(
    app: &mut crate::tui::app::App,
    api_client: &crate::cli::client::ApiClient,
) -> MeloResult<()> {
    app.albums_state.mark_loading();
    match crate::tui::view::fetch::fetch_albums(api_client.base_url()).await {
        Ok(items) => {
            app.albums_state.apply_items(items);
            load_album_songs(app, api_client).await?;
        }
        Err(err) => app.albums_state.mark_error(err.to_string()),
    }
    Ok(())
}

/// 拉取当前选中专辑的歌曲。
///
/// # 参数
/// - `app`：TUI 状态
/// - `api_client`：API 客户端
///
/// # 返回值
/// - `MeloResult<()>`：加载结果
async fn load_album_songs(
    app: &mut crate::tui::app::App,
    api_client: &crate::cli::client::ApiClient,
) -> MeloResult<()> {
    let Some(album) = app
        .albums_state
        .selected_album()
        .map(|item| item.title.clone())
    else {
        return Ok(());
    };
    app.albums_state.mark_songs_loading();
    let query = format!("album:{album}");
    match crate::tui::view::fetch::fetch_search(api_client.base_url(), &query, 100, 0).await {
        Ok(page) => {
            app.albums_state
                .apply_songs(crate::tui::view::fetch::song_rows(page.items));
        }
        Err(err) => {
            app.albums_state.songs_loading = false;
            app.albums_state.error = Some(err.to_string());
        }
    }
    Ok(())
}

/// 拉取 Settings 只读配置。
///
/// # 参数
/// - `app`：TUI 状态
/// - `api_client`：API 客户端
///
/// # 返回值
/// - `MeloResult<()>`：加载结果
async fn load_settings(
    app: &mut crate::tui::app::App,
    api_client: &crate::cli::client::ApiClient,
) -> MeloResult<()> {
    app.settings_state.mark_loading();
    match crate::tui::view::fetch::fetch_config(api_client.base_url()).await {
        Ok(value) => {
            let lines = crate::tui::view::fetch::flatten_config_lines(&value);
            app.settings_state.apply_lines(lines);
        }
        Err(err) => app.settings_state.mark_error(err.to_string()),
    }
    Ok(())
}

/// 提交 Search 查询。
///
/// # 参数
/// - `app`：TUI 状态
/// - `api_client`：API 客户端
///
/// # 返回值
/// - `MeloResult<()>`：搜索结果
async fn submit_search(
    app: &mut crate::tui::app::App,
    api_client: &crate::cli::client::ApiClient,
) -> MeloResult<()> {
    let query = app.search_state.query.trim().to_string();
    if query.is_empty() {
        app.search_state.mark_error("empty_query");
        return Ok(());
    }
    app.search_state.mark_loading();
    app.focus = crate::tui::app::FocusArea::ViewPrimary;
    match crate::tui::view::fetch::fetch_search(api_client.base_url(), &query, 50, 0).await {
        Ok(page) => {
            app.search_state
                .apply_results(query, crate::tui::view::fetch::song_rows(page.items));
        }
        Err(err) => app.search_state.mark_error(err.to_string()),
    }
    Ok(())
}

/// 激活当前视图选中项（入队 / 播放队列项）。
///
/// # 参数
/// - `app`：TUI 状态
/// - `api_client`：API 客户端
///
/// # 返回值
/// - `MeloResult<()>`：副作用结果
async fn activate_current_view_item(
    app: &mut crate::tui::app::App,
    api_client: &crate::cli::client::ApiClient,
) -> MeloResult<()> {
    match app.active_view {
        crate::tui::view::ViewKind::Queue => {
            if app.queue_titles.is_empty() {
                return Ok(());
            }
            let index = app.queue_state.selected;
            match api_client.queue_play_index(index).await {
                Ok(snapshot) => app.apply_snapshot(snapshot),
                Err(err) => {
                    app.player.last_error = Some(crate::core::model::player::PlayerErrorInfo {
                        code: "queue_play_failed".into(),
                        message: err.to_string(),
                    });
                }
            }
        }
        crate::tui::view::ViewKind::Artists
            if app.focus == crate::tui::app::FocusArea::ViewPrimary =>
        {
            load_artist_songs(app, api_client).await?;
            app.focus = crate::tui::app::FocusArea::ViewSecondary;
        }
        crate::tui::view::ViewKind::Albums
            if app.focus == crate::tui::app::FocusArea::ViewPrimary =>
        {
            load_album_songs(app, api_client).await?;
            app.focus = crate::tui::app::FocusArea::ViewSecondary;
        }
        _ => {
            if let Some((song_id, title)) = app.selected_queueable_song() {
                match crate::tui::view::fetch::queue_add_song(
                    api_client.base_url(),
                    song_id,
                    &title,
                )
                .await
                {
                    Ok(snapshot) => app.apply_snapshot(snapshot),
                    Err(err) => {
                        app.player.last_error = Some(crate::core::model::player::PlayerErrorInfo {
                            code: "queue_add_failed".into(),
                            message: err.to_string(),
                        });
                    }
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
