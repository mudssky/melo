use std::path::Path;
use std::time::Duration;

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

/// 打开可读写 `sqlx::SqlitePool`（启用外键与 15s `busy_timeout`；WAL 模式在 bootstrap 阶段持久化开启）。
///
/// # 参数
/// - `settings`：全局配置
///
/// # 返回值
/// - `MeloResult<DbPool>`：异步 SQLite 连接池
pub async fn connect(settings: &Settings) -> MeloResult<DbPool> {
    connect_path(settings.database.path.as_std_path()).await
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
