use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use crate::core::config::settings::Settings;
use crate::core::db::maintenance::checkpoint_wal;
use crate::core::error::{MeloError, MeloResult};
use crate::daemon::app::AppState;
use crate::daemon::auth::assert_auth_for_bind;
use crate::daemon::process::{daemon_bind_addr, next_bind_addr};
use crate::daemon::registry::{clear_registration, store_registration};
use crate::daemon::server::{resolve_cors_mode, router};
use crate::domain::library::scanner::{ScanMode, ScanOptions};

/// 以前台模式运行 daemon 服务端，包含自动扫描调度、优雅停机与 WAL 收口。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `MeloResult<()>`：运行结果
pub async fn run_daemon_server() -> MeloResult<()> {
    let mut settings = Settings::load()?;
    let bind_addr = if let Ok(base_url) = std::env::var("MELO_BASE_URL") {
        daemon_bind_addr(&base_url)?
    } else {
        next_bind_addr(
            &settings.daemon.host,
            settings.daemon.base_port,
            settings.daemon.port_search_limit,
        )
        .await?
    };
    // 非 loopback 必须启用鉴权且 token 非空，否则拒绝启动。
    assert_auth_for_bind(bind_addr, &settings.auth)?;
    let listener = tokio::net::TcpListener::bind(bind_addr)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    let listener_addr = listener
        .local_addr()
        .map_err(|err| MeloError::Message(err.to_string()))?;
    // MELO_BASE_URL 可以覆盖配置监听地址，CORS 必须与实际监听范围一致。
    settings.daemon.host = listener_addr.ip().to_string();
    let cors_mode = resolve_cors_mode(&settings.daemon);
    tracing::info!(
        target: "melo::daemon",
        bind = %listener_addr,
        auth_enabled = settings.auth.enabled,
        cors_mode = cors_mode.as_str(),
        "daemon_listening"
    );
    let state = AppState::from_settings(settings).await?;
    let auto_scan = spawn_library_auto_scan_tasks(state.clone());
    let shutdown_state = state.clone();
    store_registration(&state.daemon_registration(listener_addr)).await?;
    let serve_result = axum::serve(
        listener,
        router(state.clone()).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        await_daemon_shutdown_signal(&shutdown_state).await;
        shutdown_state.request_shutdown();
    })
    .await
    .map_err(|err| MeloError::Message(err.to_string()));
    state.request_shutdown();
    if let Some(task) = auto_scan {
        let _ = task.await;
    }
    state.drain_background_tasks().await;
    if state.scan_manager.is_running() {
        tracing::warn!("scan drain timed out; skipping WAL checkpoint");
    } else if let Err(err) = checkpoint_wal(state.settings.database.path.as_std_path()).await {
        tracing::warn!(
            target: "melo::daemon",
            error = %err,
            "failed to checkpoint SQLite WAL on shutdown"
        );
    }
    let clear_result = clear_registration().await;
    serve_result?;
    clear_result?;
    Ok(())
}

/// 按运行态有效配置启动“启动后自动增量扫描”与热生效的“定时增量扫描”后台循环。
///
/// 定时循环每分钟检查一次 SQLite 运行态 `scan_interval_minutes`，在 Web 设置页修改定时扫描间隔后无需重启 daemon 即刻生效。
///
/// # 参数
/// - `state`：daemon 应用状态
///
/// # 返回值
/// - `Option<tokio::task::JoinHandle<()>>`：后台任务句柄
fn spawn_library_auto_scan_tasks(state: AppState) -> Option<tokio::task::JoinHandle<()>> {
    Some(tokio::spawn(async move {
        let runtime_cfg = state
            .library
            .repository()
            .get_server_runtime_config()
            .await
            .ok();
        let scan_on_startup = runtime_cfg
            .as_ref()
            .map(|c| c.scan_on_startup)
            .unwrap_or(state.settings.library.scan_on_startup);

        if scan_on_startup {
            trigger_enabled_roots_incremental_scan(&state, "startup").await;
        }

        let mut last_periodic_at = std::time::Instant::now();
        let mut ticker = tokio::time::interval(Duration::from_secs(60));
        // 跳过首拍立即触发，确保按间隔执行。
        ticker.tick().await;
        loop {
            tokio::select! {
                _ = state.wait_for_shutdown() => break,
                _ = ticker.tick() => {
                    let interval_minutes = state
                        .library
                        .repository()
                        .get_server_runtime_config()
                        .await
                        .map(|c| c.scan_interval_minutes)
                        .unwrap_or(state.settings.library.scan_interval_minutes);
                    if interval_minutes == 0 {
                        continue;
                    }
                    let period = Duration::from_secs(interval_minutes.saturating_mul(60));
                    if last_periodic_at.elapsed() >= period {
                        last_periodic_at = std::time::Instant::now();
                        trigger_enabled_roots_incremental_scan(&state, "periodic").await;
                    }
                }
            }
        }
    }))
}

/// 对全部已启用曲库根目录发起一次非阻塞增量扫描（若当前已有扫描或无目录则静默跳过）。
///
/// # 参数
/// - `state`：daemon 应用状态
/// - `reason`：触发来源标识（`startup` / `periodic`）
///
/// # 返回值
/// - 无
async fn trigger_enabled_roots_incremental_scan(state: &AppState, reason: &'static str) {
    if state.scan_manager.is_running() {
        return;
    }
    let Ok(roots) = state.library.repository().list_library_roots().await else {
        return;
    };
    let enabled_paths: Vec<PathBuf> = roots
        .into_iter()
        .filter(|r| r.enabled)
        .map(|r| PathBuf::from(r.path))
        .collect();
    if enabled_paths.is_empty() || state.shutdown_requested() {
        return;
    }
    let concurrency = state
        .library
        .repository()
        .get_server_runtime_config()
        .await
        .map(|c| c.scan_concurrency)
        .unwrap_or(state.settings.library.scan_concurrency);
    let options = ScanOptions {
        mode: ScanMode::Incremental,
        prune_missing: true,
        concurrency,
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
async fn await_daemon_shutdown_signal(state: &AppState) {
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
