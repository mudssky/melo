use sea_orm::ActiveValue::Set;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseBackend, EntityTrait, IntoActiveModel,
    PaginatorTrait, QueryFilter, Statement,
};

use crate::core::config::settings::Settings;
use crate::core::db::connection::connect;
use crate::core::db::entities::play_history;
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

/// 播放历史仓储（每 song 一行 upsert）。
#[derive(Clone)]
pub struct PlayHistoryRepository {
    settings: Settings,
}

impl PlayHistoryRepository {
    /// 创建仓储。
    ///
    /// # 参数
    /// - `settings`：全局配置
    ///
    /// # 返回值
    /// - `Self`：仓储
    pub fn new(settings: Settings) -> Self {
        Self { settings }
    }

    /// 记录或刷新一首歌的最近播放时间，并按上限裁剪。
    ///
    /// # 参数
    /// - `song_id`：歌曲 ID
    /// - `source`：可选来源标签
    ///
    /// # 返回值
    /// - `MeloResult<()>`：写入结果
    pub async fn touch_play(&self, song_id: i64, source: Option<&str>) -> MeloResult<()> {
        if song_id <= 0 {
            return Ok(());
        }
        let connection = connect(&self.settings).await?;
        let now = crate::core::db::now_text();
        let existing = play_history::Entity::find()
            .filter(play_history::Column::SongId.eq(song_id))
            .one(&connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        if let Some(model) = existing {
            let mut active: play_history::ActiveModel = model.into_active_model();
            active.played_at = Set(now);
            if let Some(source) = source {
                active.source = Set(Some(source.to_string()));
            }
            active
                .update(&connection)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
        } else {
            play_history::ActiveModel {
                song_id: Set(song_id),
                played_at: Set(now),
                source: Set(source.map(ToString::to_string)),
                ..Default::default()
            }
            .insert(&connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        }

        self.prune_locked(&connection, DEFAULT_PLAY_HISTORY_LIMIT)
            .await
    }

    /// 列出最近播放（按 played_at 倒序）。
    ///
    /// # 参数
    /// - `limit`：条数上限（至少 1，默认 50，最大 500）
    ///
    /// # 返回值
    /// - `MeloResult<Vec<PlayHistoryItem>>`：列表
    pub async fn list_recent(&self, limit: usize) -> MeloResult<Vec<PlayHistoryItem>> {
        let limit = limit.clamp(1, DEFAULT_PLAY_HISTORY_LIMIT as usize);
        let connection = connect(&self.settings).await?;
        let rows = connection
            .query_all(Statement::from_sql_and_values(
                DatabaseBackend::Sqlite,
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
                [(limit as i64).into()],
            ))
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        rows.into_iter()
            .map(|row| {
                Ok(PlayHistoryItem {
                    song_id: row.try_get("", "song_id")?,
                    title: row.try_get("", "title")?,
                    path: row.try_get("", "path")?,
                    duration_seconds: row.try_get("", "duration_seconds")?,
                    played_at: row.try_get("", "played_at")?,
                    source: row.try_get("", "source")?,
                    artist: row.try_get("", "artist")?,
                    album: row.try_get("", "album")?,
                })
            })
            .collect::<Result<Vec<_>, sea_orm::DbErr>>()
            .map_err(|err| MeloError::Message(err.to_string()))
    }

    /// 返回当前历史行数（测试用）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<u64>`：行数
    pub async fn count(&self) -> MeloResult<u64> {
        let connection = connect(&self.settings).await?;
        play_history::Entity::find()
            .count(&connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))
    }

    /// 将历史裁剪到指定上限（保留最新）。
    ///
    /// # 参数
    /// - `max_rows`：最多保留行数
    ///
    /// # 返回值
    /// - `MeloResult<()>`：裁剪结果
    pub async fn prune_to(&self, max_rows: u64) -> MeloResult<()> {
        let connection = connect(&self.settings).await?;
        self.prune_locked(&connection, max_rows).await
    }

    /// 按上限删除最旧记录。
    ///
    /// # 参数
    /// - `connection`：数据库连接
    /// - `max_rows`：最多保留行数
    ///
    /// # 返回值
    /// - `MeloResult<()>`：裁剪结果
    async fn prune_locked(
        &self,
        connection: &impl ConnectionTrait,
        max_rows: u64,
    ) -> MeloResult<()> {
        let total = play_history::Entity::find()
            .count(connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        if total <= max_rows {
            return Ok(());
        }

        connection
            .execute(Statement::from_sql_and_values(
                DatabaseBackend::Sqlite,
                "DELETE FROM play_history
                 WHERE id NOT IN (
                   SELECT id FROM play_history
                   ORDER BY CAST(played_at AS INTEGER) DESC, id DESC
                   LIMIT ?
                 )",
                [(max_rows as i64).into()],
            ))
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(())
    }
}
