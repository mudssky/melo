use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, Weak};
use std::time::Duration;
use tokio::runtime::{Handle, Id};
use tokio::sync::OnceCell;

use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};

use crate::core::config::settings::Settings;
use crate::core::error::{MeloError, MeloResult};

/// 默认数据库连接池类型（v2.0 为 SQLite；预留 `--features postgres` 扩展位）。
pub type DbPool = SqlitePool;

/// 生成 SQLite 连接字符串（便于日志和诊断输出）。
///
/// # 参数
/// - `settings`：全局配置
///
/// # 返回值
/// - `String`：SQLite 连接 URL
pub fn database_url(settings: &Settings) -> String {
    let path = settings.database.path.as_str().replace('\\', "/");
    format!("sqlite://{path}?mode=rwc")
}

type PoolCell = OnceCell<DbPool>;
type PoolKey = (Id, PathBuf);
static POOLS: LazyLock<Mutex<HashMap<PoolKey, Weak<PoolCell>>>> = LazyLock::new(Mutex::default);

/// 在同一 runtime 内按数据库路径共享可读写 `sqlx::SqlitePool`（启用外键与 15s `busy_timeout`；WAL 模式在 bootstrap 阶段持久化开启）。
///
/// # 参数
/// - `settings`：全局配置
///
/// # 返回值
/// - `MeloResult<DbPool>`：异步 SQLite 连接池
pub async fn connect(settings: &Settings) -> MeloResult<DbPool> {
    let path = std::path::absolute(settings.database.path.as_std_path())
        .map_err(|err| MeloError::Message(err.to_string()))?;
    let key = (Handle::current().id(), path.clone());
    // 锁仅保护索引；同库的首次并发连接交给 OnceCell，数据库操作不持有全局锁。
    let cell = {
        let mut pools = POOLS.lock().unwrap_or_else(|e| e.into_inner());
        pools.retain(|_, weak| weak.strong_count() > 0);
        let entry = pools.entry(key).or_default();
        match entry.upgrade() {
            Some(cell) if !cell.get().is_some_and(DbPool::is_closed) => cell,
            _ => {
                let cell = Arc::new(PoolCell::new());
                *entry = Arc::downgrade(&cell);
                cell
            }
        }
    };
    let pool = cell
        .get_or_try_init(|| async {
            let pool = connect_path(&path).await?;
            // 由所属 runtime 保活；显式 close 或 runtime 停止时释放，静态索引不持有连接。
            let owner = Arc::clone(&cell);
            let closed = pool.close_event();
            tokio::spawn(async move {
                closed.await;
                drop(owner);
            });
            Ok::<_, MeloError>(pool)
        })
        .await?;
    Ok(pool.clone())
}

/// 按给定文件路径打开可读写 SQLite 连接池。
///
/// # 参数
/// - `path`：SQLite 数据库文件路径
///
/// # 返回值
/// - `MeloResult<DbPool>`：异步 SQLite 连接池
pub async fn connect_path(path: &Path) -> MeloResult<DbPool> {
    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .synchronous(SqliteSynchronous::Normal)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(15));

    SqlitePoolOptions::new()
        .max_connections(4)
        .idle_timeout(Duration::from_secs(5))
        .connect_with(options)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))
}

/// 初始化专用连接：在 bootstrap 阶段一次性持久化开启 WAL 日志模式。
///
/// # 参数
/// - `path`：SQLite 数据库文件路径
///
/// # 返回值
/// - `MeloResult<DbPool>`：开启 WAL 的 SQLite 连接池
pub async fn connect_for_bootstrap(path: &Path) -> MeloResult<DbPool> {
    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(15));

    SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))
}

/// 以严格只读模式打开 SQLite 连接池（供 `melo db query` 等诊断入口使用）。
///
/// # 参数
/// - `path`：SQLite 数据库文件路径
///
/// # 返回值
/// - `MeloResult<SqlitePool>`：只读连接池
pub async fn connect_readonly(path: &Path) -> MeloResult<SqlitePool> {
    let options = SqliteConnectOptions::new()
        .filename(path)
        .read_only(true)
        .busy_timeout(Duration::from_secs(15));

    SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))
}
