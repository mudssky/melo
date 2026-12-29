use async_trait::async_trait;
use sqlx::{Row, SqlitePool};

use crate::core::config::settings::Settings;
use crate::core::db::connection::connect;
use crate::core::db::traits::PlayHistoryStore;
use crate::core::error::{MeloError, MeloResult};

/// 默认最多保留的最近播放条数。
pub const DEFAULT_PLAY_HISTORY_LIMIT: u64 = 500;

/// 最近播放列表项。
#[derive(Debug, Clone, PartialEq)]
pub struct PlayHistoryItem {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 标题。
    pub title: String,
    /// 艺术家名（可选）。
    pub artist: Option<String>,
    /// 专辑名（可选）。
    pub album: Option<String>,
    /// 最近播放时间文本。
    pub played_at: String,
    /// 时长秒（可选）。
    pub duration_seconds: Option<f64>,
    /// 文件路径。
    pub path: String,
    /// 可选来源。
    pub source: Option<String>,
}

/// 播放历史仓储（每 song 一行 upsert，基于 `sqlx` SQLite）。
#[derive(Clone)]
pub struct PlayHistoryRepository {
    settings: Settings,
}

impl PlayHistoryRepository {
    /// 创建仓储。
    pub fn new(settings: Settings) -> Self {
        Self { settings }
    }

    /// 记录或刷新一首歌的最近播放时间，并按上限裁剪。
    pub async fn touch_play(&self, song_id: i64, source: Option<&str>) -> MeloResult<()> {
        if song_id <= 0 {
            return Ok(());
        }
        let pool = connect(&self.settings).await?;
        let now = crate::core::db::now_text();

        sqlx::query(
            "INSERT INTO play_history (song_id, played_at, source)
             VALUES (?, ?, ?)
             ON CONFLICT(song_id) DO UPDATE SET
                 played_at = excluded.played_at,
                 source = COALESCE(excluded.source, play_history.source)",
        )
        .bind(song_id)
        .bind(&now)
        .bind(source)
        .execute(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        self.prune_locked(&pool, DEFAULT_PLAY_HISTORY_LIMIT).await
    }

    /// 列出最近播放（按 played_at 倒序）。
    pub async fn list_recent(&self, limit: usize) -> MeloResult<Vec<PlayHistoryItem>> {
        let limit = limit.clamp(1, DEFAULT_PLAY_HISTORY_LIMIT as usize);
        let pool = connect(&self.settings).await?;
        let rows = sqlx::query(
            "SELECT h.song_id AS song_id,
                    s.title AS title,
                    s.path AS path,
                    s.duration_seconds AS duration_seconds,
                    h.played_at AS played_at,
                    h.source AS source,
                    a.name AS artist,
                    al.title AS album
             FROM play_history h
             JOIN songs s ON s.id = h.song_id
             LEFT JOIN artists a ON a.id = s.artist_id
             LEFT JOIN albums al ON al.id = s.album_id
             ORDER BY CAST(h.played_at AS INTEGER) DESC, h.id DESC
             LIMIT ?",
        )
        .bind(limit as i64)
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        rows.into_iter()
            .map(|row| {
                Ok(PlayHistoryItem {
                    song_id: row.try_get("song_id")?,
                    title: row.try_get("title")?,
                    path: row.try_get("path")?,
                    duration_seconds: row.try_get("duration_seconds")?,
                    played_at: row.try_get("played_at")?,
                    source: row.try_get("source")?,
                    artist: row.try_get("artist")?,
                    album: row.try_get("album")?,
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()
            .map_err(|err| MeloError::Message(err.to_string()))
    }

    /// 返回当前历史行数（测试用）。
    pub async fn count(&self) -> MeloResult<u64> {
        let pool = connect(&self.settings).await?;
        let count = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM play_history")
            .fetch_one(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(count as u64)
    }

    /// 将历史裁剪到指定上限（保留最新）。
    pub async fn prune_to(&self, max_rows: u64) -> MeloResult<()> {
        let pool = connect(&self.settings).await?;
        self.prune_locked(&pool, max_rows).await
    }

    /// 按上限删除最旧记录。
    async fn prune_locked(&self, pool: &SqlitePool, max_rows: u64) -> MeloResult<()> {
        let total = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM play_history")
            .fetch_one(pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))? as u64;
        if total <= max_rows {
            return Ok(());
        }

        sqlx::query(
            "DELETE FROM play_history
             WHERE id NOT IN (
               SELECT id FROM play_history
               ORDER BY CAST(played_at AS INTEGER) DESC, id DESC
               LIMIT ?
             )",
        )
        .bind(max_rows as i64)
        .execute(pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(())
    }
}

#[async_trait]
impl PlayHistoryStore for PlayHistoryRepository {
    async fn touch_play(&self, song_id: i64, source: Option<&str>) -> MeloResult<()> {
        Self::touch_play(self, song_id, source).await
    }

    async fn list_recent(&self, limit: usize) -> MeloResult<Vec<PlayHistoryItem>> {
        Self::list_recent(self, limit).await
    }
}
