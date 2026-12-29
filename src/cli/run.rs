use crate::cli::args::{
    CliArgs, Command, DaemonCommand, DbCommand, LibraryCommand, PlayerCommand, PlayerModeCommand,
    PlaylistCommand, QueueCommand, TasksCommand, TrackCommand,
};
use crate::cli::observe::{ObservedDaemon, observe_read_only_daemon, print_unavailable_and_error};
use crate::cli::output::{emit_success, set_format};
use crate::cli::tasks_wait::{WaitDecision, decide_wait_outcome, is_matching_task};
use crate::core::error::{MeloError, MeloResult};

/// 解析命令行参数并交给后续子命令实现。
///
/// # 参数
/// - 无
///
/// # 返回
/// - `MeloResult<()>`：解析成功时返回 `Ok(())`
pub async fn run() -> MeloResult<()> {
    let raw_args = std::env::args_os().collect::<Vec<_>>();
    let prepared = crate::cli::global_flags::prepare_args(&raw_args)?;
    run_prepared(prepared).await
}

/// 执行预解析后的 CLI 参数。
///
/// # 参数
/// - `prepared`：预解析后的参数与日志覆盖项
///
/// # 返回
/// - `MeloResult<()>`：执行结果
pub async fn run_prepared(prepared: crate::cli::global_flags::PreparedArgs) -> MeloResult<()> {
    set_format(prepared.output_format);
    tracing::info!(target: "melo::cli::startup", "loading_settings");
    let raw_args = prepared.clap_args.clone();
    match crate::cli::dispatch::dispatch_args(&prepared.dispatch_args) {
        crate::cli::dispatch::Dispatch::DefaultLaunch => {
            let settings = crate::core::config::settings::Settings::load()?;
            let resolved_cli = crate::core::logging::resolve_logging_options(
                &settings,
                crate::core::logging::LogComponent::Cli,
                &prepared.logging,
            );
            let launch_cwd = std::env::current_dir()
                .map_err(|err| crate::core::error::MeloError::Message(err.to_string()))?;
            let launch_cwd_text = launch_cwd_text(&launch_cwd);
            let (base_url, source_label, startup_notice) = {
                let _mirror = if prepared.logging.verbose {
                    Some(crate::core::logging::attach_daemon_log_mirror(
                        crate::core::logging::daemon_log_path(&settings),
                        resolved_cli.prefix_enabled,
                        settings.logging.daemon_prefix.clone(),
                    ))
                } else {
                    None
                };
                tracing::info!(target: "melo::cli::startup", "resolving_base_url");
                let ensured = crate::daemon::manager::ensure_running_with_logging(
                    &settings,
                    &prepared.logging,
                )
                .await?;
                report_daemon_override_notice(
                    &settings,
                    &prepared.logging,
                    ensured.already_running,
                );
                let base_url = ensured.base_url;
                let home = crate::cli::client::ApiClient::new(base_url.clone())
                    .tui_home()
                    .await?;
                let decision =
                    crate::cli::launch::choose_default_launch_decision(&launch_cwd, &home);
                let (source_label, startup_notice) = match decision {
                    crate::cli::launch::DefaultLaunchDecision::PreserveCurrentSession {
                        ..
                    } => (None, Some("Continuing current playback".to_string())),
                    crate::cli::launch::DefaultLaunchDecision::OpenLaunchCwd { launch_cwd } => {
                        if let Some(line) = render_scan_cli_lines(&launch_cwd).first() {
                            println!("{line}");
                        }
                        let opened = crate::cli::client::ApiClient::new(base_url.clone())
                            .open_target(launch_cwd.clone(), "cwd_dir")
                            .await?;
                        if let Some(line) = render_scan_cli_lines(&opened.source_label).get(1) {
                            println!("{line}");
                        }
                        (Some(opened.source_label), None)
                    }
                };
                (base_url, source_label, startup_notice)
            };

            return crate::tui::run::start(
                base_url,
                crate::tui::run::LaunchContext {
                    launch_cwd: Some(launch_cwd_text),
                    source_label,
                    startup_notice,
                    footer_hints_enabled: settings.tui.show_footer_hints,
                },
            )
            .await;
        }
        crate::cli::dispatch::Dispatch::DirectOpen(target) => {
            let settings = crate::core::config::settings::Settings::load()?;
            let resolved_cli = crate::core::logging::resolve_logging_options(
                &settings,
                crate::core::logging::LogComponent::Cli,
                &prepared.logging,
            );
            let (base_url, source_label) = {
                let _mirror = if prepared.logging.verbose {
                    Some(crate::core::logging::attach_daemon_log_mirror(
                        crate::core::logging::daemon_log_path(&settings),
                        resolved_cli.prefix_enabled,
                        settings.logging.daemon_prefix.clone(),
                    ))
                } else {
                    None
                };
                tracing::info!(target: "melo::cli::startup", target = %target, "opening_explicit_target");
                let ensured = crate::daemon::manager::ensure_running_with_logging(
                    &settings,
                    &prepared.logging,
                )
                .await?;
                report_daemon_override_notice(
                    &settings,
                    &prepared.logging,
                    ensured.already_running,
                );
                let base_url = ensured.base_url;
                let mode = if std::path::Path::new(&target).is_dir() {
                    "path_dir"
                } else {
                    "path_file"
                };
                if mode == "path_dir"
                    && let Some(line) = render_scan_cli_lines(&target).first()
                {
                    println!("{line}");
                }
                let opened = crate::cli::client::ApiClient::new(base_url.clone())
                    .open_target(target, mode)
                    .await?;
                if mode == "path_dir"
                    && let Some(line) = render_scan_cli_lines(&opened.source_label).get(1)
                {
                    println!("{line}");
                }
                (base_url, opened.source_label)
            };
            return crate::tui::run::start(
                base_url,
                crate::tui::run::LaunchContext {
                    launch_cwd: None,
                    source_label: Some(source_label),
                    startup_notice: None,
                    footer_hints_enabled: settings.tui.show_footer_hints,
                },
            )
            .await;
        }
        crate::cli::dispatch::Dispatch::Clap => {}
    }

    let args = crate::cli::help::parse_cli_args(raw_args)?;
    run_clap(args, &prepared.logging).await
}

/// 执行标准 Clap 子命令分发。
///
/// # 参数
/// - `args`：解析后的 CLI 参数
/// - `logging`：当前命令的日志覆盖项
///
/// # 返回
/// - `MeloResult<()>`：执行结果
async fn run_clap(
    args: CliArgs,
    logging: &crate::core::logging::CliLogOverrides,
) -> MeloResult<()> {
    match args.command {
        Some(Command::Status) => match observe_read_only_daemon().await? {
            ObservedDaemon::Running {
                client, docs_url, ..
            } => {
                let snapshot = client.status().await?;
                emit_success(&serde_json::json!({
                    "snapshot": snapshot,
                    "docs": docs_url,
                }))?;
            }
            ObservedDaemon::Unavailable { reason, hint } => {
                return Err(print_unavailable_and_error(&reason, &hint));
            }
        },
        Some(Command::Play) => {
            let snapshot = daemon_client_with_autostart(logging)
                .await?
                .post_json("/api/player/play")
                .await?;
            emit_success(&snapshot)?;
        }
        Some(Command::Pause) => {
            let snapshot = daemon_client()
                .await?
                .post_json("/api/player/pause")
                .await?;
            emit_success(&snapshot)?;
        }
        Some(Command::Toggle) => {
            let snapshot = daemon_client()
                .await?
                .post_json("/api/player/toggle")
                .await?;
            emit_success(&snapshot)?;
        }
        Some(Command::Next) => {
            let snapshot = daemon_client().await?.post_json("/api/player/next").await?;
            emit_success(&snapshot)?;
        }
        Some(Command::Prev) => {
            let snapshot = daemon_client().await?.post_json("/api/player/prev").await?;
            emit_success(&snapshot)?;
        }
        Some(Command::Stop) => {
            let snapshot = daemon_client().await?.post_json("/api/player/stop").await?;
            emit_success(&snapshot)?;
        }
        Some(Command::Tui) => {
            let settings = crate::core::config::settings::Settings::load()?;
            let ensured =
                crate::daemon::manager::ensure_running_with_logging(&settings, logging).await?;
            report_daemon_override_notice(&settings, logging, ensured.already_running);
            let base_url = ensured.base_url;
            crate::tui::run::start(
                base_url,
                crate::tui::run::LaunchContext {
                    launch_cwd: None,
                    source_label: None,
                    startup_notice: None,
                    footer_hints_enabled: settings.tui.show_footer_hints,
                },
            )
            .await?;
        }
        Some(Command::Daemon {
            command: Some(DaemonCommand::Run),
        }) => {
            run_daemon_server().await?;
        }
        Some(Command::Daemon { command }) => {
            crate::cli::daemon::run_daemon_command(command).await?;
        }
        Some(Command::Player {
            command: PlayerCommand::Volume { value },
        }) => {
            let snapshot = daemon_client().await?.player_volume(value).await?;
            emit_success(&snapshot)?;
        }
        Some(Command::Player {
            command: PlayerCommand::Mute,
        }) => {
            let snapshot = daemon_client().await?.player_mute().await?;
            emit_success(&snapshot)?;
        }
        Some(Command::Player {
            command: PlayerCommand::Unmute,
        }) => {
            let snapshot = daemon_client().await?.player_unmute().await?;
            emit_success(&snapshot)?;
        }
        Some(Command::Player {
            command: PlayerCommand::Seek { target },
        }) => {
            let snapshot = daemon_client()
                .await?
                .post_json_with_body("/api/player/seek", serde_json::json!({ "target": target }))
                .await?;
            emit_success(&snapshot)?;
        }
        Some(Command::Player {
            command:
                PlayerCommand::Mode {
                    command: PlayerModeCommand::Show,
                },
        }) => match observe_read_only_daemon().await? {
            ObservedDaemon::Running { client, .. } => {
                let snapshot = client.player_mode_show().await?;
                emit_success(&snapshot)?;
            }
            ObservedDaemon::Unavailable { reason, hint } => {
                return Err(print_unavailable_and_error(&reason, &hint));
            }
        },
        Some(Command::Player {
            command:
                PlayerCommand::Mode {
                    command: PlayerModeCommand::Repeat { mode },
                },
        }) => {
            let snapshot = daemon_client().await?.player_mode_repeat(&mode).await?;
            emit_success(&snapshot)?;
        }
        Some(Command::Player {
            command:
                PlayerCommand::Mode {
                    command: PlayerModeCommand::Shuffle { enabled },
                },
        }) => {
            let snapshot = daemon_client()
                .await?
                .player_mode_shuffle(parse_bool_flag(&enabled))
                .await?;
            emit_success(&snapshot)?;
        }
        Some(Command::Player {
            command: PlayerCommand::SkipNext,
        }) => {
            // 与 Command::Next 分离：只推进 current，不启动服务器出声。
            let snapshot = daemon_client().await?.skip_next().await?;
            emit_success(&snapshot)?;
        }
        Some(Command::Player {
            command: PlayerCommand::SkipPrev,
        }) => {
            let snapshot = daemon_client().await?.skip_prev().await?;
            emit_success(&snapshot)?;
        }
        Some(Command::Queue {
            command: QueueCommand::Add { song_ids },
        }) => {
            if song_ids.is_empty() {
                return Err(crate::core::error::MeloError::Message(
                    "queue add requires at least one song id".to_string(),
                ));
            }
            let settings = crate::core::config::settings::Settings::load()?;
            let items = crate::domain::library::service::LibraryService::with_lofty(settings)
                .queue_items_for_song_ids(&song_ids)
                .await?;
            let snapshot = daemon_client()
                .await?
                .post_json_with_body("/api/queue/add", serde_json::json!({ "items": items }))
                .await?;
            emit_success(&snapshot)?;
        }
        Some(Command::Queue {
            command: QueueCommand::Show,
        }) => match observe_read_only_daemon().await? {
            ObservedDaemon::Running { client, .. } => {
                let snapshot = client.queue_show().await?;
                emit_success(&snapshot)?;
            }
            ObservedDaemon::Unavailable { reason, hint } => {
                return Err(print_unavailable_and_error(&reason, &hint));
            }
        },
        Some(Command::Queue {
            command: QueueCommand::Remove { index },
        }) => {
            let snapshot = daemon_client().await?.queue_remove(index).await?;
            emit_success(&snapshot)?;
        }
        Some(Command::Queue {
            command: QueueCommand::Move { from, to },
        }) => {
            let snapshot = daemon_client().await?.queue_move(from, to).await?;
            emit_success(&snapshot)?;
        }
        Some(Command::Queue {
            command: QueueCommand::Clear,
        }) => {
            let snapshot = daemon_client().await?.queue_clear().await?;
            emit_success(&snapshot)?;
        }
        Some(Command::Queue {
            command: QueueCommand::Play { index },
        }) => {
            let snapshot = daemon_client().await?.queue_play_index(index).await?;
            emit_success(&snapshot)?;
        }
        Some(Command::Queue {
            command: QueueCommand::Select { index },
        }) => {
            // 与 queue play 分离：只改 current，不启动服务器出声。
            let snapshot = daemon_client().await?.queue_select(index).await?;
            emit_success(&snapshot)?;
        }
        Some(Command::Library { command }) => {
            let client = match &command {
                LibraryCommand::List { .. }
                | LibraryCommand::Search { .. }
                | LibraryCommand::Show { .. }
                | LibraryCommand::Stats => match observe_read_only_daemon().await? {
                    ObservedDaemon::Running { client, .. } => client,
                    ObservedDaemon::Unavailable { reason, hint } => {
                        return Err(print_unavailable_and_error(&reason, &hint));
                    }
                },
                LibraryCommand::Scan { .. } => daemon_client_with_autostart(logging).await?,
            };
            crate::cli::library::run_library_command(command, &client).await?;
        }
        Some(Command::Playlist { command }) => {
            let client = match &command {
                PlaylistCommand::Promote { .. } | PlaylistCommand::Cleanup { .. } => None,
                PlaylistCommand::List
                | PlaylistCommand::Show { .. }
                | PlaylistCommand::Preview { .. } => match observe_read_only_daemon().await? {
                    ObservedDaemon::Running { client, .. } => Some(client),
                    ObservedDaemon::Unavailable { reason, hint } => {
                        return Err(print_unavailable_and_error(&reason, &hint));
                    }
                },
                PlaylistCommand::Create { .. }
                | PlaylistCommand::Delete { .. }
                | PlaylistCommand::Rename { .. }
                | PlaylistCommand::Add { .. }
                | PlaylistCommand::Remove { .. }
                | PlaylistCommand::Load { .. }
                | PlaylistCommand::Sync { .. } => {
                    Some(daemon_client_with_autostart(logging).await?)
                }
            };
            crate::cli::playlist::run_playlist_command(command, client.as_ref()).await?;
        }
        Some(Command::Db {
            command: DbCommand::Path,
        }) => {
            let settings = crate::core::config::settings::Settings::load()?;
            println!("{}", settings.database.path);
        }
        Some(Command::Db {
            command: DbCommand::Init,
        }) => {
            let settings = crate::core::config::settings::Settings::load()?;
            crate::core::db::bootstrap::DatabaseBootstrap::new(&settings)
                .init()
                .await?;
            println!("ok");
        }
        Some(Command::Db {
            command: DbCommand::Migrate,
        }) => {
            // migrate 与 init 共享同一套 migration 入口，保持 CLI 语义对齐。
            let settings = crate::core::config::settings::Settings::load()?;
            crate::core::db::bootstrap::DatabaseBootstrap::new(&settings)
                .init()
                .await?;
            println!("ok");
        }
        Some(Command::Db {
            command: DbCommand::Doctor,
        }) => {
            let settings = crate::core::config::settings::Settings::load()?;
            let path = settings.database.path.as_std_path();
            let exists = path.exists();
            let mut ok = exists;
            let mut detail = if exists {
                "database file exists".to_string()
            } else {
                "database file missing".to_string()
            };
            let mut session_report = serde_json::Value::Null;
            if exists {
                match crate::core::db::bootstrap::DatabaseBootstrap::new(&settings)
                    .init()
                    .await
                {
                    Ok(()) => {
                        detail = "database reachable and migrations applied".to_string();
                        match crate::core::db::connection::connect(&settings).await {
                            Ok(db) => {
                                let store =
                                    crate::domain::player::session_store::PlayerSessionStore::new(
                                        db,
                                    );
                                match store.check_integrity().await {
                                    Ok(report) => {
                                        if !report.ok {
                                            // 会话损坏不阻塞数据库本体可达，但在 detail 中提示。
                                            detail = format!(
                                                "{detail}; session integrity: {}",
                                                report.detail
                                            );
                                        }
                                        session_report = serde_json::to_value(report)
                                            .unwrap_or(serde_json::Value::Null);
                                    }
                                    Err(err) => {
                                        detail = format!(
                                            "{detail}; session integrity check failed: {err}"
                                        );
                                        session_report = serde_json::json!({
                                            "ok": false,
                                            "detail": err.to_string(),
                                        });
                                    }
                                }
                            }
                            Err(err) => {
                                ok = false;
                                detail = format!("database check failed: {err}");
                            }
                        }
                    }
                    Err(err) => {
                        ok = false;
                        detail = format!("database check failed: {err}");
                    }
                }
            }
            let covers = {
                let cache =
                    crate::domain::library::cover_cache::CoverCache::from_settings(&settings);
                let stats = cache.stats();
                let hashes =
                    crate::domain::library::repository::LibraryRepository::new(settings.clone())
                        .list_artwork_hashes()
                        .await
                        .unwrap_or_default();
                let live: std::collections::HashSet<&str> =
                    hashes.iter().map(String::as_str).collect();
                let mut orphan_count = 0u64;
                if let Ok(entries) = std::fs::read_dir(cache.root()) {
                    for entry in entries.flatten() {
                        let path = entry.path();
                        if !path.is_file() {
                            continue;
                        }
                        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                            continue;
                        };
                        let stem = name
                            .strip_suffix("_thumb.webp")
                            .or_else(|| {
                                std::path::Path::new(name)
                                    .file_stem()
                                    .and_then(|stem| stem.to_str())
                            })
                            .unwrap_or(name);
                        if stem.len() == 40
                            && stem.bytes().all(|b| b.is_ascii_hexdigit())
                            && !live.contains(stem)
                        {
                            orphan_count += 1;
                        }
                    }
                }
                serde_json::json!({
                    "dir": stats.dir,
                    "file_count": stats.file_count,
                    "total_bytes": stats.total_bytes,
                    "max_bytes": stats.max_bytes,
                    "ref_count": hashes.len(),
                    "orphan_count": orphan_count,
                })
            };
            emit_success(&serde_json::json!({
                "ok": ok,
                "path": settings.database.path.as_str(),
                "detail": detail,
                "session": session_report,
                "covers": covers,
            }))?;
            if !ok {
                return Err(crate::core::error::MeloError::Message(detail));
            }
        }
        Some(Command::Db {
            command: DbCommand::Vacuum,
        }) => {
            let settings = crate::core::config::settings::Settings::load()?;
            crate::core::db::maintenance::vacuum(settings.database.path.as_std_path()).await?;
            // 可选：清理无 DB 引用的封面缓存文件
            let cache = crate::domain::library::cover_cache::CoverCache::from_settings(&settings);
            let repo = crate::domain::library::repository::LibraryRepository::new(settings.clone());
            if !repo.is_path_under_read_only_root(cache.root()).await? {
                let hashes = repo.list_artwork_hashes().await?;
                cache.cleanup_orphans(&hashes)?;
            }
        }
        Some(Command::Db {
            command: DbCommand::Backup { dest },
        }) => {
            let settings = crate::core::config::settings::Settings::load()?;
            let dest = dest.unwrap_or_else(|| format!("{}.backup", settings.database.path));
            crate::core::db::maintenance::backup(
                settings.database.path.as_std_path(),
                std::path::Path::new(&dest),
            )
            .await?;
            println!("{dest}");
        }
        Some(Command::Db {
            command: DbCommand::Query { sql, limit },
        }) => {
            crate::cli::db_query::run_db_query(&sql, limit).await?;
        }
        Some(Command::Db {
            command: DbCommand::ImportBeets { src, dest, dry_run },
        }) => {
            crate::cli::import_beets::run_import_beets(&src, dest.as_deref(), dry_run).await?;
        }
        Some(Command::Config { command }) => {
            crate::cli::config::run_config_command(command).await?;
        }
        Some(Command::Bootstrap) => match observe_read_only_daemon().await? {
            ObservedDaemon::Running { client, .. } => {
                // 只读启动包：不 play、不改 queue、不出声。
                let snapshot = client.bootstrap().await?;
                emit_success(&snapshot)?;
            }
            ObservedDaemon::Unavailable { reason, hint } => {
                return Err(print_unavailable_and_error(&reason, &hint));
            }
        },
        Some(Command::Track {
            command: TrackCommand::Content { song_id },
        }) => match observe_read_only_daemon().await? {
            ObservedDaemon::Running { client, .. } => {
                let content = client.track_content(song_id).await?;
                emit_success(&content)?;
            }
            ObservedDaemon::Unavailable { reason, hint } => {
                return Err(print_unavailable_and_error(&reason, &hint));
            }
        },
        Some(Command::Tools) => {
            // 静态表，不依赖 daemon；供 Agent/MCP 发现命令与出声语义。
            emit_success(&crate::cli::tools_catalog::list_tools_catalog())?;
        }
        Some(Command::Tasks {
            command: TasksCommand::Show,
        }) => match observe_read_only_daemon().await? {
            ObservedDaemon::Running { client, .. } => {
                let task = client.tasks_current().await?;
                emit_success(&serde_json::json!({
                    "ok": true,
                    "task": task,
                }))?;
            }
            ObservedDaemon::Unavailable { reason, hint } => {
                return Err(print_unavailable_and_error(&reason, &hint));
            }
        },
        Some(Command::Tasks {
            command:
                TasksCommand::Wait {
                    timeout_ms,
                    interval_ms,
                    task_id,
                },
        }) => {
            run_tasks_wait(timeout_ms, interval_ms, task_id.as_deref()).await?;
        }
        Some(Command::Watch { events, max_events }) => {
            // 流式 NDJSON：不走 emit_success 数组包装。
            crate::cli::watch::run_watch(&events, max_events).await?;
        }
        _ => {}
    }

    Ok(())
}

/// 轮询当前 runtime task 直至完成/失败/空闲/超时。
///
/// 默认：启动时 current 已为 None → 立即成功 `reason=idle`。
///
/// # 参数
/// - `timeout_ms`：最长等待毫秒
/// - `interval_ms`：轮询间隔毫秒
/// - `expected_task_id`：可选期望 task_id
///
/// # 返回值
/// - `MeloResult<()>`：成功已 emit；失败返回错误供 A0 envelope
async fn run_tasks_wait(
    timeout_ms: u64,
    interval_ms: u64,
    expected_task_id: Option<&str>,
) -> MeloResult<()> {
    let client = match observe_read_only_daemon().await? {
        ObservedDaemon::Running { client, .. } => client,
        ObservedDaemon::Unavailable { reason, hint } => {
            return Err(print_unavailable_and_error(&reason, &hint));
        }
    };

    let timeout = std::time::Duration::from_millis(timeout_ms.max(1));
    let interval = std::time::Duration::from_millis(interval_ms.max(1));
    let started = std::time::Instant::now();
    let mut saw_matching_task = false;

    loop {
        let task = client.tasks_current().await?;
        if is_matching_task(task.as_ref(), expected_task_id) {
            saw_matching_task = true;
        }

        match decide_wait_outcome(task.as_ref(), expected_task_id, saw_matching_task) {
            WaitDecision::Continue => {}
            WaitDecision::SuccessIdle => {
                emit_success(&serde_json::json!({
                    "ok": true,
                    "task": null,
                    "reason": "idle",
                }))?;
                return Ok(());
            }
            WaitDecision::Success { task } => {
                emit_success(&serde_json::json!({
                    "ok": true,
                    "task": task,
                }))?;
                return Ok(());
            }
            WaitDecision::Failed { message } => {
                return Err(MeloError::Message(format!("runtime_task_failed:{message}")));
            }
            WaitDecision::MismatchedTask { expected, actual } => {
                return Err(MeloError::Message(format!(
                    "api_error:1:task_id_mismatch:expected={expected}:actual={actual}"
                )));
            }
        }

        if started.elapsed() >= timeout {
            return Err(MeloError::Message(format!(
                "timeout:runtime_task_wait:timeout_ms={timeout_ms}"
            )));
        }

        tokio::time::sleep(interval).await;
    }
}

/// 生成目录扫描启动阶段要输出给 CLI 的提示行。
///
/// # 参数
/// - `source_label`：当前扫描来源标签
///
/// # 返回值
/// - `Vec<String>`：按顺序返回启动提示与切入 TUI 提示
fn render_scan_cli_lines(source_label: &str) -> Vec<String> {
    vec![
        format!("Scanning {source_label}..."),
        "Launching TUI, background scan continues...".to_string(),
    ]
}

/// 将启动目录格式化为稳定的文本表示。
///
/// # 参数
/// - `path`：运行时捕获到的当前目录
///
/// # 返回值
/// - `String`：可传给 TUI 与测试断言的目录文本
pub fn launch_cwd_text(path: &std::path::Path) -> String {
    path.to_string_lossy().into_owned()
}

/// 构造一个基于发现逻辑的 daemon 客户端。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `MeloResult<crate::cli::client::ApiClient>`：发现后的客户端
async fn daemon_client() -> MeloResult<crate::cli::client::ApiClient> {
    let settings = crate::core::config::settings::Settings::load()?;
    crate::cli::client::ApiClient::from_discovery(&settings).await
}

/// 构造一个允许自动拉起 daemon 的客户端。
///
/// # 参数
/// - `logging`：当前命令的日志覆盖项
///
/// # 返回值
/// - `MeloResult<crate::cli::client::ApiClient>`：自动拉起后的客户端
async fn daemon_client_with_autostart(
    logging: &crate::core::logging::CliLogOverrides,
) -> MeloResult<crate::cli::client::ApiClient> {
    let settings = crate::core::config::settings::Settings::load()?;
    let ensured = crate::daemon::manager::ensure_running_with_logging(&settings, logging).await?;
    report_daemon_override_notice(&settings, logging, ensured.already_running);
    Ok(crate::cli::client::ApiClient::new(ensured.base_url))
}

/// 在当前命令链路里输出 daemon 覆盖范围受限提示。
///
/// # 参数
/// - `settings`：全局配置
/// - `logging`：当前命令的日志覆盖项
/// - `daemon_already_running`：当前命令是否复用了已有 daemon
///
/// # 返回值
/// - 无
fn report_daemon_override_notice(
    settings: &crate::core::config::settings::Settings,
    logging: &crate::core::logging::CliLogOverrides,
    daemon_already_running: bool,
) {
    if let Some(notice) =
        crate::core::logging::daemon_override_notice(settings, logging, daemon_already_running)
    {
        tracing::warn!(target: "melo::cli::startup", "{notice}");
    }
}

/// 以前台模式运行 daemon 服务端。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `MeloResult<()>`：运行结果
async fn run_daemon_server() -> MeloResult<()> {
    let mut settings = crate::core::config::settings::Settings::load()?;
    let bind_addr = if let Ok(base_url) = std::env::var("MELO_BASE_URL") {
        crate::daemon::process::daemon_bind_addr(&base_url)?
    } else {
        crate::daemon::process::next_bind_addr(
            &settings.daemon.host,
            settings.daemon.base_port,
            settings.daemon.port_search_limit,
        )
        .await?
    };
    // 非 loopback 必须启用鉴权且 token 非空，否则拒绝启动。
    crate::daemon::auth::assert_auth_for_bind(bind_addr, &settings.auth)?;
    let listener = tokio::net::TcpListener::bind(bind_addr)
        .await
        .map_err(|err| crate::core::error::MeloError::Message(err.to_string()))?;
    let listener_addr = listener
        .local_addr()
        .map_err(|err| crate::core::error::MeloError::Message(err.to_string()))?;
    // MELO_BASE_URL 可以覆盖配置监听地址，CORS 必须与实际监听范围一致。
    settings.daemon.host = listener_addr.ip().to_string();
    let cors_mode = crate::daemon::server::resolve_cors_mode(&settings.daemon);
    tracing::info!(
        target: "melo::daemon",
        bind = %listener_addr,
        auth_enabled = settings.auth.enabled,
        cors_mode = cors_mode.as_str(),
        "daemon_listening"
    );
    let state = crate::daemon::app::AppState::from_settings(settings).await?;
    let auto_scan = spawn_library_auto_scan_tasks(state.clone());
    let shutdown_state = state.clone();
    crate::daemon::registry::store_registration(&state.daemon_registration(listener_addr)).await?;
    let serve_result = axum::serve(
        listener,
        crate::daemon::server::router(state.clone())
            .into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        await_daemon_shutdown_signal(&shutdown_state).await;
        shutdown_state.request_shutdown();
    })
    .await
    .map_err(|err| crate::core::error::MeloError::Message(err.to_string()));
    state.request_shutdown();
    if let Some(task) = auto_scan {
        let _ = task.await;
    }
    state.drain_background_tasks().await;
    if state.scan_manager.is_running() {
        tracing::warn!("scan drain timed out; skipping WAL checkpoint");
    } else if let Err(err) =
        crate::core::db::maintenance::checkpoint_wal(state.settings.database.path.as_std_path())
            .await
    {
        tracing::warn!(target:"melo::daemon",error=%err,"failed to checkpoint SQLite WAL on shutdown");
    }
    let clear_result = crate::daemon::registry::clear_registration().await;
    serve_result?;
    clear_result?;
    Ok(())
}

/// 按配置启动可选的“启动后自动增量扫描”与“定时增量扫描”后台循环。
///
/// # 参数
/// - `state`：daemon 应用状态
///
/// # 返回值
/// - 无
fn spawn_library_auto_scan_tasks(
    state: crate::daemon::app::AppState,
) -> Option<tokio::task::JoinHandle<()>> {
    let scan_on_startup = state.settings.library.scan_on_startup;
    let interval_minutes = state.settings.library.scan_interval_minutes;
    if !scan_on_startup && interval_minutes == 0 {
        return None;
    }

    Some(tokio::spawn(async move {
        if scan_on_startup {
            trigger_enabled_roots_incremental_scan(&state, "startup").await;
        }
        if interval_minutes == 0 {
            return;
        }
        let period = std::time::Duration::from_secs(interval_minutes.saturating_mul(60));
        let mut ticker = tokio::time::interval(period);
        // 跳过首拍立即触发，确保间隔严格生效。
        ticker.tick().await;
        loop {
            tokio::select! {
                _ = state.wait_for_shutdown() => break,
                _ = ticker.tick() => {
                    trigger_enabled_roots_incremental_scan(&state, "periodic").await;
                }
            }
        }
    }))
}

/// 对全部已启用曲库根目录发起一次非阻塞增量扫描（若当前已有扫描或无目录则静默跳过）。
async fn trigger_enabled_roots_incremental_scan(
    state: &crate::daemon::app::AppState,
    reason: &'static str,
) {
    if state.scan_manager.is_running() {
        return;
    }
    let Ok(roots) = state.library.repository().list_library_roots().await else {
        return;
    };
    let enabled_paths: Vec<std::path::PathBuf> = roots
        .into_iter()
        .filter(|r| r.enabled)
        .map(|r| std::path::PathBuf::from(r.path))
        .collect();
    if enabled_paths.is_empty() || state.shutdown_requested() {
        return;
    }
    let options = crate::domain::library::scanner::ScanOptions {
        mode: crate::domain::library::scanner::ScanMode::Incremental,
        prune_missing: true,
        concurrency: state.settings.library.scan_concurrency,
    };
    match state.scan_manager.start_background_scan(
        state.library.clone(),
        Some(state.runtime_tasks_store()),
        enabled_paths,
        options,
    ) {
        Ok(job) => {
            tracing::info!(
                target: "melo::daemon",
                reason,
                job_id = %job.job_id,
                roots = job.roots.len(),
                "library_auto_scan_started"
            );
        }
        Err(err) => {
            tracing::debug!(
                target: "melo::daemon",
                reason,
                error = %err,
                "library_auto_scan_skipped"
            );
        }
    }
}

/// 等待 API 关闭请求或进程信号（SIGINT/SIGTERM）。
///
/// # 参数
/// - `state`：daemon 应用状态
///
/// # 返回值
/// - 无
async fn await_daemon_shutdown_signal(state: &crate::daemon::app::AppState) {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};

        let mut sigterm = match signal(SignalKind::terminate()) {
            Ok(signal) => signal,
            Err(err) => {
                tracing::warn!(
                    target: "melo::daemon",
                    error = %err,
                    "failed to install SIGTERM handler"
                );
                state.wait_for_shutdown().await;
                return;
            }
        };
        let mut sigint = match signal(SignalKind::interrupt()) {
            Ok(signal) => signal,
            Err(err) => {
                tracing::warn!(
                    target: "melo::daemon",
                    error = %err,
                    "failed to install SIGINT handler"
                );
                state.wait_for_shutdown().await;
                return;
            }
        };

        tokio::select! {
            _ = state.wait_for_shutdown() => {}
            _ = sigterm.recv() => {
                tracing::info!(target: "melo::daemon", "received SIGTERM");
            }
            _ = sigint.recv() => {
                tracing::info!(target: "melo::daemon", "received SIGINT");
            }
        }
    }

    #[cfg(not(unix))]
    {
        tokio::select! {
            _ = state.wait_for_shutdown() => {}
            result = tokio::signal::ctrl_c() => {
                if let Err(err) = result {
                    tracing::warn!(
                        target: "melo::daemon",
                        error = %err,
                        "failed while waiting for ctrl_c"
                    );
                } else {
                    tracing::info!(target: "melo::daemon", "received ctrl_c");
                }
            }
        }
    }
}

/// 解析 CLI 中的布尔开关值。
///
/// # 参数
/// - `value`：原始字符串
///
/// # 返回
/// - `bool`：解析后的布尔值
fn parse_bool_flag(value: &str) -> bool {
    matches!(value, "1" | "true" | "on" | "yes")
}

#[cfg(test)]
mod tests;
