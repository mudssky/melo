use std::fs;

use crate::core::config::settings::Settings;
use crate::core::db::connection::connect_for_bootstrap;
use crate::core::error::{MeloError, MeloResult};

/// 内嵌于二进制的 SQLite 数据库迁移集（由 `sqlx::migrate!()` 编译期校验）。
static SQLITE_MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations/sqlite");

/// 数据库初始化器，负责确保目录存在、WAL 生效并按顺序执行 `sqlx` 迁移。
pub struct DatabaseBootstrap<'a> {
    settings: &'a Settings,
}

impl<'a> DatabaseBootstrap<'a> {
    /// 创建新的数据库初始化器。
    ///
    /// # 参数
    /// - `settings`：全局配置
    ///
    /// # 返回值
    /// - `Self`：数据库初始化器
    pub fn new(settings: &'a Settings) -> Self {
        Self { settings }
    }

    /// 初始化数据库并执行所有未完成的 `sqlx` 迁移。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<()>`：初始化结果
    pub async fn init(&self) -> MeloResult<()> {
        let path = self.settings.database.path.as_std_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|err| map_prepare_error("create_dir", err))?;
        }

        let pool = connect_for_bootstrap(path)
            .await
            .map_err(|err| map_prepare_error("connect", err))?;
        SQLITE_MIGRATOR
            .run(&pool)
            .await
            .map_err(|err| map_prepare_error("migrate", err))?;
        backfill_missing_lyrics_plain(&pool)
            .await
            .map_err(|err| map_prepare_error("backfill_lyrics_plain", err))?;
        Ok(())
    }

    /// 为 daemon 与 CLI 运行时准备数据库。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<()>`：准备结果
    pub async fn prepare_runtime_database(&self) -> MeloResult<()> {
        self.init().await
    }
}

/// 一次性幂等回填存量带歌词歌曲的 `lyrics_plain` 纯文本列（由触发器同步刷新 `songs_fts`）。
async fn backfill_missing_lyrics_plain(pool: &sqlx::SqlitePool) -> Result<(), sqlx::Error> {
    use sqlx::Row;

    let rows = sqlx::query(
        "SELECT id, lyrics FROM songs WHERE lyrics IS NOT NULL AND lyrics_plain IS NULL",
    )
    .fetch_all(pool)
    .await?;
    if rows.is_empty() {
        return Ok(());
    }

    let mut tx = pool.begin().await?;
    for row in rows {
        let id: i64 = row.try_get("id")?;
        let raw: String = row.try_get("lyrics")?;
        let plain = crate::domain::library::lyrics::plain_lyrics_from_raw(&raw);
        sqlx::query("UPDATE songs SET lyrics_plain = ? WHERE id = ?")
            .bind(plain)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// 统一包装数据库准备阶段错误。
fn map_prepare_error(stage: &str, err: impl std::fmt::Display) -> MeloError {
    MeloError::Message(format!("failed to prepare database: {stage}: {err}"))
}
