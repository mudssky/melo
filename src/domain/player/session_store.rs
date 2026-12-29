use std::collections::HashSet;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::Mutex;

use async_trait::async_trait;
use serde::Serialize;
use sqlx::{QueryBuilder, Row};

use crate::core::db::connection::DbPool;
use crate::core::db::traits::PlayerSessionStoreTrait;
use crate::core::error::{MeloError, MeloResult};
use crate::core::model::player::{PlaybackState, QueueItem, RepeatMode};

/// 持久化的播放器会话快照。
#[derive(Debug, Clone, PartialEq)]
pub struct PersistedPlayerSession {
    /// 当前播放状态。
    pub playback_state: PlaybackState,
    /// 当前队列索引。
    pub queue_index: Option<usize>,
    /// 最近一次已知播放位置。
    pub position_seconds: Option<f64>,
    /// 当前循环模式。
    pub repeat_mode: RepeatMode,
    /// 是否启用随机播放。
    pub shuffle_enabled: bool,
    /// 当前完整队列。
    pub queue: Vec<QueueItem>,
}

/// 播放会话完整性检查结果，供 doctor 输出。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlayerSessionIntegrity {
    /// 是否存在持久化会话。
    pub present: bool,
    /// 会话队列长度。
    pub queue_len: usize,
    /// 当前队列索引。
    pub queue_index: Option<usize>,
    /// 索引是否落在队列范围内。
    pub queue_index_valid: bool,
    /// 已从媒体库消失的 song_id。
    pub missing_song_ids: Vec<i64>,
    /// 会话是否可认为完整。
    pub ok: bool,
    /// 人类可读说明。
    pub detail: String,
}

/// 播放会话持久化仓储（基于 `sqlx` SQLite）。
#[derive(Clone)]
pub struct PlayerSessionStore {
    db: DbPool,
    saved_queue: Arc<Mutex<Option<SavedQueue>>>,
}

struct SavedQueue {
    session_id: i64,
    items: Vec<QueueItem>,
}

impl PlayerSessionStore {
    /// 创建新的播放器会话仓储。
    pub fn new(db: DbPool) -> Self {
        Self {
            db,
            saved_queue: Arc::new(Mutex::new(None)),
        }
    }

    /// 判断当前会话是否值得落盘。
    pub fn should_persist(
        &self,
        previous: Option<&PersistedPlayerSession>,
        current: &PersistedPlayerSession,
    ) -> bool {
        let Some(previous) = previous else {
            return true;
        };

        previous.playback_state != current.playback_state
            || previous.queue_index != current.queue_index
            || previous.queue != current.queue
            || previous.repeat_mode != current.repeat_mode
            || previous.shuffle_enabled != current.shuffle_enabled
            || match (previous.position_seconds, current.position_seconds) {
                (Some(a), Some(b)) => (a - b).abs() >= 1.0,
                (None, None) => false,
                _ => true,
            }
    }

    /// 在单个事务中原子保存当前播放器会话。
    pub async fn save(&self, session: &PersistedPlayerSession) -> MeloResult<()> {
        // 同一仓储的所有 clone 共用上次已提交队列。用 header id 约束更新，
        // 防止另一仓储替换快照后把本次进度写到完全不同的队列上。
        let mut saved = self.saved_queue.lock().await;
        if let Some(previous) = saved.as_ref()
            && previous.items == session.queue
        {
            let result = sqlx::query(
                "UPDATE player_sessions SET playback_state = ?, queue_index = ?, position_seconds = ?,
                    repeat_mode = ?, shuffle_enabled = ?, updated_at = ? WHERE id = ?"
            )
            .bind(session.playback_state.as_str())
            .bind(session.queue_index.map(|value| value as i64))
            .bind(session.position_seconds)
            .bind(session.repeat_mode.as_str())
            .bind(session.shuffle_enabled)
            .bind(current_timestamp_string())
            .bind(previous.session_id)
            .execute(&self.db).await.map_err(|err| MeloError::Message(err.to_string()))?;
            if result.rows_affected() == 1 {
                return Ok(());
            }
        }
        let mut tx = self
            .db
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        sqlx::query("DELETE FROM player_session_items")
            .execute(&mut *tx)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        sqlx::query("DELETE FROM player_sessions")
            .execute(&mut *tx)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        let header_id = sqlx::query(
            "INSERT INTO player_sessions
             (playback_state, queue_index, position_seconds, repeat_mode, shuffle_enabled, updated_at)
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(session.playback_state.as_str())
        .bind(session.queue_index.map(|value| value as i64))
        .bind(session.position_seconds)
        .bind(session.repeat_mode.as_str())
        .bind(session.shuffle_enabled)
        .bind(current_timestamp_string())
        .execute(&mut *tx)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?
        .last_insert_rowid();

        // 每批 768 个绑定参数，兼容变量数量上限较小的 SQLite。
        const BATCH: usize = 128;
        for (batch, items) in session.queue.chunks(BATCH).enumerate() {
            let mut query = QueryBuilder::<sqlx::Sqlite>::new(
                "INSERT INTO player_session_items
                 (session_id, position, song_id, path, title, duration_seconds) ",
            );
            query.push_values(items.iter().enumerate(), |mut row, (offset, item)| {
                row.push_bind(header_id)
                    .push_bind((batch * BATCH + offset) as i64)
                    .push_bind(item.song_id)
                    .push_bind(&item.path)
                    .push_bind(&item.title)
                    .push_bind(item.duration_seconds);
            });
            query
                .build()
                .execute(&mut *tx)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
        }

        tx.commit()
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        *saved = Some(SavedQueue {
            session_id: header_id,
            items: session.queue.clone(),
        });
        Ok(())
    }

    /// 读取最近一次持久化的播放器会话，并过滤已不存在的曲目。
    pub async fn load(&self) -> MeloResult<Option<PersistedPlayerSession>> {
        let Some(raw) = self.load_raw().await? else {
            return Ok(None);
        };
        Ok(Some(self.sanitize_session(raw).await?))
    }

    /// 检查持久化会话完整性，不修改库内容。
    pub async fn check_integrity(&self) -> MeloResult<PlayerSessionIntegrity> {
        let Some(raw) = self.load_raw().await? else {
            return Ok(PlayerSessionIntegrity {
                present: false,
                queue_len: 0,
                queue_index: None,
                queue_index_valid: true,
                missing_song_ids: Vec::new(),
                ok: true,
                detail: "no player session stored".to_string(),
            });
        };

        let missing_song_ids = self.missing_song_ids(&raw.queue).await?;
        let queue_index_valid = raw
            .queue_index
            .map(|index| index < raw.queue.len())
            .unwrap_or(true);
        let ok = missing_song_ids.is_empty() && queue_index_valid;
        let detail = if !ok {
            format!(
                "session queue_len={} missing={} queue_index_valid={}",
                raw.queue.len(),
                missing_song_ids.len(),
                queue_index_valid
            )
        } else {
            format!(
                "session ok queue_len={} queue_index={:?}",
                raw.queue.len(),
                raw.queue_index
            )
        };

        Ok(PlayerSessionIntegrity {
            present: true,
            queue_len: raw.queue.len(),
            queue_index: raw.queue_index,
            queue_index_valid,
            missing_song_ids,
            ok,
            detail,
        })
    }

    /// 读取未过滤的原始会话快照。
    async fn load_raw(&self) -> MeloResult<Option<PersistedPlayerSession>> {
        let Some(header) = sqlx::query(
            "SELECT id, playback_state, queue_index, position_seconds, repeat_mode, shuffle_enabled
             FROM player_sessions
             LIMIT 1",
        )
        .fetch_optional(&self.db)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?
        else {
            return Ok(None);
        };

        let header_id: i64 = header
            .try_get("id")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let playback_state_text: String = header
            .try_get("playback_state")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let queue_index: Option<i64> = header
            .try_get("queue_index")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let position_seconds: Option<f64> = header
            .try_get("position_seconds")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let repeat_mode_text: String = header
            .try_get("repeat_mode")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let shuffle_enabled: bool = header
            .try_get("shuffle_enabled")
            .map_err(|err| MeloError::Message(err.to_string()))?;

        let rows = sqlx::query(
            "SELECT song_id, path, title, duration_seconds
             FROM player_session_items
             WHERE session_id = ?
             ORDER BY position ASC",
        )
        .bind(header_id)
        .fetch_all(&self.db)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        let queue = rows
            .into_iter()
            .map(|row| {
                Ok(QueueItem {
                    song_id: row.try_get("song_id")?,
                    path: row.try_get("path")?,
                    title: row.try_get("title")?,
                    duration_seconds: row.try_get("duration_seconds")?,
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()
            .map_err(|err| MeloError::Message(err.to_string()))?;

        Ok(Some(PersistedPlayerSession {
            playback_state: parse_playback_state(&playback_state_text),
            queue_index: queue_index.map(|value| value as usize),
            position_seconds,
            repeat_mode: parse_repeat_mode(&repeat_mode_text),
            shuffle_enabled,
            queue,
        }))
    }

    /// 过滤不存在的 song，并修正索引/进度。
    async fn sanitize_session(
        &self,
        session: PersistedPlayerSession,
    ) -> MeloResult<PersistedPlayerSession> {
        let existing = self.existing_song_ids(&session.queue).await?;
        let mut kept = Vec::with_capacity(session.queue.len());
        let mut new_index = None;

        for (index, item) in session.queue.into_iter().enumerate() {
            if existing.contains(&item.song_id) {
                if session.queue_index == Some(index) {
                    new_index = Some(kept.len());
                }
                kept.push(item);
                continue;
            }

            tracing::warn!(
                target: "melo::player::session",
                song_id = item.song_id,
                title = %item.title,
                "filtered missing song from persisted session queue"
            );
        }

        let position_seconds = if new_index.is_some() {
            session.position_seconds
        } else {
            None
        };

        Ok(PersistedPlayerSession {
            playback_state: session.playback_state,
            queue_index: new_index,
            position_seconds,
            repeat_mode: session.repeat_mode,
            shuffle_enabled: session.shuffle_enabled,
            queue: kept,
        })
    }

    /// 返回队列中仍存在于 songs 表的 song_id 集合。
    async fn existing_song_ids(&self, queue: &[QueueItem]) -> MeloResult<HashSet<i64>> {
        if queue.is_empty() {
            return Ok(HashSet::new());
        }

        let mut ids = HashSet::new();
        for batch in queue.chunks(900) {
            let mut qb = QueryBuilder::<sqlx::Sqlite>::new("SELECT id FROM songs WHERE id IN (");
            let mut separated = qb.separated(", ");
            for item in batch {
                separated.push_bind(item.song_id);
            }
            separated.push_unseparated(")");
            ids.extend(
                qb.build_query_scalar::<i64>()
                    .fetch_all(&self.db)
                    .await
                    .map_err(|err| MeloError::Message(err.to_string()))?,
            );
        }
        Ok(ids)
    }

    /// 返回队列中已从 songs 表消失的 song_id。
    async fn missing_song_ids(&self, queue: &[QueueItem]) -> MeloResult<Vec<i64>> {
        let existing = self.existing_song_ids(queue).await?;
        let mut missing = Vec::new();
        let mut seen = HashSet::new();
        for item in queue {
            if existing.contains(&item.song_id) || !seen.insert(item.song_id) {
                continue;
            }
            missing.push(item.song_id);
        }
        Ok(missing)
    }
}

#[async_trait]
impl PlayerSessionStoreTrait for PlayerSessionStore {
    async fn save(&self, session: &PersistedPlayerSession) -> MeloResult<()> {
        Self::save(self, session).await
    }

    async fn load(&self) -> MeloResult<Option<PersistedPlayerSession>> {
        Self::load(self).await
    }

    async fn check_integrity(&self) -> MeloResult<PlayerSessionIntegrity> {
        Self::check_integrity(self).await
    }
}

fn parse_playback_state(value: &str) -> PlaybackState {
    match value {
        "idle" => PlaybackState::Idle,
        "playing" => PlaybackState::Playing,
        "paused" => PlaybackState::Paused,
        "stopped" => PlaybackState::Stopped,
        "error" => PlaybackState::Error,
        _ => PlaybackState::Idle,
    }
}

fn parse_repeat_mode(value: &str) -> RepeatMode {
    match value {
        "one" => RepeatMode::One,
        "all" => RepeatMode::All,
        _ => RepeatMode::Off,
    }
}

fn current_timestamp_string() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs().to_string())
        .unwrap_or_else(|_| "0".to_string())
}

#[cfg(test)]
mod tests;
