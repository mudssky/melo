use std::net::SocketAddr;

use crate::core::config::settings::Settings;
use crate::core::db::maintenance::checkpoint_wal;
use crate::core::error::{MeloError, MeloResult};
use crate::daemon::app::AppState;
use crate::daemon::auth::assert_auth_for_bind;
use crate::daemon::job_center::spawn_jobloom_runtime;
use crate::daemon::process::{daemon_bind_addr, next_bind_addr};
use crate::daemon::registry::{clear_registration_for_pid, store_registration};
use crate::daemon::server::{resolve_cors_mode, router};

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
    let (jobloom_stop, jobloom_task) = spawn_jobloom_runtime(state.clone());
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
    jobloom_stop.cancel();
    state.drain_background_tasks().await;
    if let Err(err) = jobloom_task.await {
        tracing::warn!(
            target: "melo::daemon",
            error = %err,
            "jobloom runtime task failed during shutdown"
        );
    }
    if state.scan_manager.is_running() {
        tracing::warn!("scan drain timed out; skipping WAL checkpoint");
    } else {
        if let Err(err) = checkpoint_wal(state.settings.database.path.as_std_path()).await {
            tracing::warn!(
                target: "melo::daemon",
                error = %err,
                "failed to checkpoint SQLite WAL on shutdown"
            );
        }
        if let Some(jobloom_db) = &state.jobloom_db_path
            && let Err(err) = checkpoint_wal(jobloom_db).await
        {
            tracing::warn!(
                target: "melo::daemon",
                error = %err,
                "failed to checkpoint JobLoom SQLite WAL on shutdown"
            );
        }
    }
    let clear_result = clear_registration_for_pid(std::process::id()).await;
    serve_result?;
    clear_result?;
    Ok(())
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
