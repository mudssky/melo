//! JobLoom 统一后台任务队列、定时调度与内嵌控制台集成模块。
//!
//! 职责边界：
//! - 为 Melo daemon 打开独立于主曲库数据库的 `jobloom.db`（WAL 模式、外键与忙超时均逐连接配置），避免与高频曲库查询产生写锁竞争；
//! - 注册并热同步 `library_scan` 等内置定时任务（复用现有 `LibraryScanManager::run_scan_and_wait`，同步保持旧进度条接口兼容）；
//! - 组装受 Melo 既有 `AuthPrincipal` 鉴权保护的 `/_jobloom/` Ops API 与内嵌 WebUI 路由；
//! - 监督 JobLoom worker/scheduler/reconciler 运行时并在 daemon 停机时优雅排空。

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use jobloom::{
    CancellationToken, DatabaseNamingConfig, JobLoom, JobLoomError, MemoryBackend, OpsService,
    Permission, RuntimeOptions, ScheduleDef, SqliteBackend, WebUiService,
};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};

use crate::core::error::{MeloError, MeloResult};
use crate::daemon::app::AppState;
use crate::daemon::auth::AuthPrincipal;
use crate::domain::library::scanner::{ScanJobStatus, ScanMode, ScanOptions};

/// JobLoom 服务标识名（用于健康快照与未来联邦监控视图）。
pub const JOBLOOM_SERVICE_NAME: &str = "melo";

/// 定时增量扫描曲库的 JobLoom 调度任务 ID。
pub const SCHEDULE_LIBRARY_SCAN_ID: &str = "library_scan";

/// 当 `scan_interval_minutes == 0`（关闭自动定时扫描）时，保留给手动「立即运行」的占位周期（秒）。
const DEFAULT_PAUSED_SCAN_INTERVAL_SECS: u64 = 3600;

/// JobLoom 默认工作队列名。
pub const JOBLOOM_DEFAULT_QUEUE: &str = "melo";

/// 根据 Melo 主 SQLite 数据库路径推导同目录的独立 `jobloom.db` 路径。
///
/// 生产路径（如 `.../melo.db`）推导为同级 `jobloom.db`；
/// 测试临时路径（如 `.../app-state-<uuid>.db`）推导为 `<stem>-jobloom.db`，防止并行测试争抢同一文件。
///
/// # 参数
/// - `main_db_path`：Melo 主曲库 SQLite 路径
///
/// # 返回值
/// - `PathBuf`：独立 JobLoom SQLite 文件路径
pub fn derive_jobloom_db_path(main_db_path: &Path) -> PathBuf {
    let parent = main_db_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let stem = main_db_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("melo");
    if stem.eq_ignore_ascii_case("melo") {
        parent.join("jobloom.db")
    } else {
        parent.join(format!("{stem}-jobloom.db"))
    }
}

/// 构造内存版 JobLoom 实例（仅用于同步单测构造 `AppState::with_backend` 等无异步落库场景）。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `JobLoom`：内存后端实例
pub fn memory_jobloom() -> JobLoom {
    JobLoom::with_backend(JOBLOOM_SERVICE_NAME, Arc::new(MemoryBackend::new()))
}

/// 打开独立 `jobloom.db` SQLite 后端并自动执行 JobLoom schema 迁移。
///
/// 使用 `SqliteConnectOptions::new().filename(...)` 构造连接参数，兼容 Linux/macOS/Windows 路径及含空格路径。
///
/// # 参数
/// - `main_db_path`：Melo 主曲库 SQLite 路径（用于定位同级数据目录）
///
/// # 返回值
/// - `MeloResult<(JobLoom, PathBuf)>`：初始化完成的 JobLoom 实例及其数据库路径
pub async fn open_sqlite_jobloom(main_db_path: &Path) -> MeloResult<(JobLoom, PathBuf)> {
    let db_path = derive_jobloom_db_path(main_db_path);
    if let Some(parent) = db_path.parent()
        && !parent.as_os_str().is_empty()
    {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|err| MeloError::Message(format!("jobloom_dir_create_failed: {err}")))?;
    }

    let connect_options = SqliteConnectOptions::new()
        .filename(&db_path)
        .create_if_missing(true)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(5))
        .journal_mode(SqliteJournalMode::Wal);

    let pool = SqlitePoolOptions::new()
        .max_connections(8)
        .connect_with(connect_options)
        .await
        .map_err(|err| MeloError::Message(format!("jobloom_sqlite_connect_failed: {err}")))?;

    let backend = SqliteBackend::from_pool(pool, DatabaseNamingConfig::default(), true)
        .await
        .map_err(|err| MeloError::Message(format!("jobloom_sqlite_init_failed: {err}")))?;

    Ok((
        JobLoom::with_backend(JOBLOOM_SERVICE_NAME, Arc::new(backend)),
        db_path,
    ))
}

/// 组装挂载在 `/_jobloom/` 下的 JobLoom Ops API 与内嵌 WebUI Axum 路由。
///
/// 安全约束：
/// - 必须由外层 `auth_middleware` 与 `origin_guard` 先行鉴权；
/// - `OpsService::with_authorizer` 二次校验请求扩展中存在 `AuthPrincipal`，防止任何未经过 Melo 鉴权层的请求访问控制面。
///
/// # 参数
/// - `loom`：JobLoom 实例
///
/// # 返回值
/// - `axum::Router`：可直接 `.nest("/_jobloom/", ...)` 的子路由
pub fn build_jobloom_router(loom: JobLoom) -> axum::Router {
    let ops = OpsService::new(loom)
        .with_writes()
        .with_authorizer(|parts, _permission| {
            if parts.extensions.get::<AuthPrincipal>().is_some() {
                Ok(())
            } else {
                Err(JobLoomError::Unauthorized)
            }
        });
    let ui = WebUiService::new(ops).with_permissions([Permission::Control, Permission::Replay]);
    ui.into_router()
}

/// 注册或热更新 `library_scan` 定时增量扫描调度任务。
///
/// - `interval_minutes > 0`：设置周期为 `interval_minutes * 60` 秒并确保处于启用/运行态；
/// - `interval_minutes == 0`：保留调度定义（允许用户在 `/_jobloom/` 中手动点击「立即运行」），但自动调度置为暂停态。
///
/// # 参数
/// - `state`：Melo 应用状态
/// - `interval_minutes`：当前生效的定时扫描间隔（分钟，`0` 表示关闭自动定时）
///
/// # 返回值
/// - `MeloResult<()>`：注册/同步结果
pub async fn sync_library_scan_schedule(state: &AppState, interval_minutes: u64) -> MeloResult<()> {
    let interval_seconds = if interval_minutes == 0 {
        DEFAULT_PAUSED_SCAN_INTERVAL_SECS
    } else {
        interval_minutes.saturating_mul(60).max(60)
    };

    let mut def = ScheduleDef::every(SCHEDULE_LIBRARY_SCAN_ID, interval_seconds);
    def.name = "曲库定时增量扫描".to_string();
    def.description = Some("定期扫描已启用曲库根目录并清理失效索引".to_string());
    def.allow_concurrent = false;

    let library = state.library.clone();
    let scan_manager = state.scan_manager.clone();
    let runtime_tasks = state.runtime_tasks_store();
    let default_concurrency = state.settings.library.scan_concurrency;
    let shutdown_rx = state.subscribe_shutdown();
    let state_loom = state.jobloom.clone();

    state
        .jobloom
        .register_schedule(def, move || {
            let library = library.clone();
            let scan_manager = scan_manager.clone();
            let runtime_tasks = Arc::clone(&runtime_tasks);
            let shutdown_rx = shutdown_rx.clone();
            let state_loom = state_loom.clone();
            async move {
                if *shutdown_rx.borrow() {
                    return Ok(Some("已跳过：服务正在关闭".to_string()));
                }
                if scan_manager.is_running() {
                    return Ok(Some("已跳过：已有曲库扫描任务正在执行".to_string()));
                }
                let roots = library
                    .repository()
                    .list_library_roots()
                    .await
                    .map_err(|err| format!("读取曲库目录失败：{err}"))?;
                let enabled_paths: Vec<PathBuf> = roots
                    .into_iter()
                    .filter(|r| r.enabled)
                    .map(|r| PathBuf::from(r.path))
                    .collect();
                if enabled_paths.is_empty() {
                    return Ok(Some("已跳过：当前没有已启用的曲库根目录".to_string()));
                }
                let concurrency = library
                    .repository()
                    .get_server_runtime_config()
                    .await
                    .map(|c| c.scan_concurrency)
                    .unwrap_or(default_concurrency);
                let options = ScanOptions {
                    mode: ScanMode::Incremental,
                    prune_missing: true,
                    concurrency,
                };
                match scan_manager
                    .run_scan_and_wait(
                        library.clone(),
                        Some(runtime_tasks),
                        enabled_paths,
                        options,
                    )
                    .await
                {
                    Ok(snap) => match snap.status {
                        ScanJobStatus::Completed => {
                            if snap.added_count > 0 {
                                let library_for_scrape = library.clone();
                                let loom_for_scrape = state_loom.clone();
                                tokio::spawn(async move {
                                    let _ = crate::daemon::auto_scrape::enqueue_eligible_auto_scrape_songs(
                                        &library_for_scrape,
                                        &loom_for_scrape,
                                    )
                                    .await;
                                });
                            }
                            Ok(Some(format!(
                                "roots={} added={} updated={} moved={} pruned={} skipped={}",
                                snap.roots.len(),
                                snap.added_count,
                                snap.updated_count,
                                snap.moved_count,
                                snap.pruned_count,
                                snap.skipped_count
                            )))
                        }
                        ScanJobStatus::Cancelled => Ok(Some("扫描已取消".to_string())),
                        ScanJobStatus::Failed => Err(snap
                            .warnings
                            .first()
                            .cloned()
                            .or_else(|| snap.errors.first().map(|e| e.error.clone()))
                            .unwrap_or_else(|| "曲库扫描执行失败".to_string())),
                        ScanJobStatus::Running => Ok(Some("扫描进行中".to_string())),
                    },
                    Err(err) => {
                        let text = err.to_string();
                        if text.contains("library_scan_already_running") {
                            Ok(Some("已跳过：已有曲库扫描任务正在执行".to_string()))
                        } else {
                            Err(text)
                        }
                    }
                }
            }
        })
        .await
        .map_err(|err| MeloError::Message(format!("jobloom_register_schedule_failed: {err}")))?;

    if interval_minutes == 0 {
        state
            .jobloom
            .backend()
            .pause_schedule(SCHEDULE_LIBRARY_SCAN_ID)
            .await
            .map_err(|err| MeloError::Message(format!("jobloom_pause_schedule_failed: {err}")))?;
    } else {
        state
            .jobloom
            .backend()
            .resume_schedule(SCHEDULE_LIBRARY_SCAN_ID)
            .await
            .map_err(|err| MeloError::Message(format!("jobloom_resume_schedule_failed: {err}")))?;
    }

    Ok(())
}

/// 启动 JobLoom 后台监督运行时（Worker + Scheduler + Reconciler），并按运行态配置触发一次启动后增量扫描。
///
/// # 参数
/// - `state`：daemon 应用状态
///
/// # 返回值
/// - `(CancellationToken, tokio::task::JoinHandle<()>)`：停机取消令牌与后台运行时句柄
pub fn spawn_jobloom_runtime(state: AppState) -> (CancellationToken, tokio::task::JoinHandle<()>) {
    let stop = CancellationToken::new();
    let stop_for_task = stop.clone();

    let handle = tokio::spawn(async move {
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
        let interval_minutes = runtime_cfg
            .as_ref()
            .map(|c| c.scan_interval_minutes)
            .unwrap_or(state.settings.library.scan_interval_minutes);

        if let Err(err) = sync_library_scan_schedule(&state, interval_minutes).await {
            tracing::warn!(
                target: "melo::daemon",
                error = %err,
                "failed to sync library_scan schedule on startup"
            );
        } else if scan_on_startup && !stop_for_task.is_cancelled() {
            let startup_loom = state.jobloom.clone();
            tokio::spawn(async move {
                match startup_loom
                    .trigger_schedule_now(SCHEDULE_LIBRARY_SCAN_ID)
                    .await
                {
                    Ok(run) => {
                        tracing::info!(
                            target: "melo::daemon",
                            run_id = %run.id,
                            status = ?run.status,
                            summary = ?run.summary,
                            "library_startup_scan_finished"
                        );
                    }
                    Err(err) => {
                        tracing::debug!(
                            target: "melo::daemon",
                            error = %err,
                            "library_startup_scan_skipped"
                        );
                    }
                }
            });
        }

        let options = RuntimeOptions {
            queue: JOBLOOM_DEFAULT_QUEUE.to_string(),
            fair_queues: Some(vec![
                JOBLOOM_DEFAULT_QUEUE.to_string(),
                crate::daemon::auto_scrape::AUTO_SCRAPE_QUEUE.to_string(),
                crate::domain::download::MEDIA_DOWNLOAD_QUEUE.to_string(),
            ]),
            concurrency: 2,
            poll_interval: Duration::from_millis(500),
            scheduler_interval: Duration::from_secs(1),
            rescue_interval: Duration::from_secs(10),
            leader_ttl: Duration::from_secs(15),
            shutdown_grace: Duration::from_secs(10),
        };

        if let Err(err) = state.jobloom.start_with(options, stop_for_task).await {
            tracing::warn!(
                target: "melo::daemon",
                error = %err,
                "jobloom_runtime_exited_with_error"
            );
        }
    });

    (stop, handle)
}
