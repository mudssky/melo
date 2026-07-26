use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder, Set,
};
use serde::Serialize;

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

/// 播放会话持久化仓储。
#[derive(Clone)]
pub struct PlayerSessionStore {
    db: DatabaseConnection,
}

impl PlayerSessionStore {
    /// 创建新的播放器会话仓储。
    ///
    /// # 参数
    /// - `db`：数据库连接
    ///
    /// # 返回值
    /// - `Self`：播放器会话仓储
    pub fn new(db: DatabaseConnection) -> Self {
        Self { db }
    }

    /// 判断当前会话是否值得落盘。
    ///
    /// # 参数
    /// - `previous`：上一次成功落盘的会话
    /// - `current`：当前待持久化会话
    ///
    /// # 返回值
    /// - `bool`：是否应该持久化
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

    /// 保存当前播放器会话。
    ///
    /// # 参数
    /// - `session`：待保存的播放器会话
    ///
    /// # 返回值
    /// - `MeloResult<()>`：持久化结果
    pub async fn save(&self, session: &PersistedPlayerSession) -> MeloResult<()> {
        use crate::core::db::entities::{player_session_items, player_sessions};

        player_session_items::Entity::delete_many()
            .exec(&self.db)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        player_sessions::Entity::delete_many()
            .exec(&self.db)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        let header = player_sessions::ActiveModel {
            playback_state: Set(session.playback_state.as_str().to_string()),
            queue_index: Set(session.queue_index.map(|value| value as i64)),
            position_seconds: Set(session.position_seconds),
            repeat_mode: Set(session.repeat_mode.as_str().to_string()),
            shuffle_enabled: Set(session.shuffle_enabled),
            updated_at: Set(current_timestamp_string()),
            ..Default::default()
        }
        .insert(&self.db)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        for (position, item) in session.queue.iter().enumerate() {
            player_session_items::ActiveModel {
                session_id: Set(header.id),
                position: Set(position as i64),
                song_id: Set(item.song_id),
                path: Set(item.path.clone()),
                title: Set(item.title.clone()),
                duration_seconds: Set(item.duration_seconds),
                ..Default::default()
            }
            .insert(&self.db)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        }

        Ok(())
    }

    /// 读取最近一次持久化的播放器会话，并过滤已不存在的曲目。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<Option<PersistedPlayerSession>>`：读取结果
    pub async fn load(&self) -> MeloResult<Option<PersistedPlayerSession>> {
        let Some(raw) = self.load_raw().await? else {
            return Ok(None);
        };
        Ok(Some(self.sanitize_session(raw).await?))
    }

    /// 检查持久化会话完整性，不修改库内容。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSessionIntegrity>`：完整性报告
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
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<Option<PersistedPlayerSession>>`：原始会话
    async fn load_raw(&self) -> MeloResult<Option<PersistedPlayerSession>> {
        use crate::core::db::entities::{player_session_items, player_sessions};

        let Some(header) = player_sessions::Entity::find()
            .one(&self.db)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?
        else {
            return Ok(None);
        };

        let items = player_session_items::Entity::find()
            .filter(player_session_items::Column::SessionId.eq(header.id))
            .order_by_asc(player_session_items::Column::Position)
            .all(&self.db)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        Ok(Some(PersistedPlayerSession {
            playback_state: parse_playback_state(&header.playback_state),
            queue_index: header.queue_index.map(|value| value as usize),
            position_seconds: header.position_seconds,
            repeat_mode: parse_repeat_mode(&header.repeat_mode),
            shuffle_enabled: header.shuffle_enabled,
            queue: items
                .into_iter()
                .map(|item| QueueItem {
                    song_id: item.song_id,
                    path: item.path,
                    title: item.title,
                    duration_seconds: item.duration_seconds,
                })
                .collect(),
        }))
    }

    /// 过滤不存在的 song，并修正索引/进度。
    ///
    /// # 参数
    /// - `session`：原始会话
    ///
    /// # 返回值
    /// - `MeloResult<PersistedPlayerSession>`：清洗后的会话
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
    ///
    /// # 参数
    /// - `queue`：待检查队列
    ///
    /// # 返回值
    /// - `MeloResult<HashSet<i64>>`：仍存在的 song_id
    async fn existing_song_ids(&self, queue: &[QueueItem]) -> MeloResult<HashSet<i64>> {
        use crate::core::db::entities::songs;

        if queue.is_empty() {
            return Ok(HashSet::new());
        }

        let ids = queue.iter().map(|item| item.song_id).collect::<Vec<_>>();
        let models = songs::Entity::find()
            .filter(songs::Column::Id.is_in(ids))
            .all(&self.db)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(models.into_iter().map(|model| model.id).collect())
    }

    /// 返回队列中已从 songs 表消失的 song_id。
    ///
    /// # 参数
    /// - `queue`：待检查队列
    ///
    /// # 返回值
    /// - `MeloResult<Vec<i64>>`：缺失 song_id（保持队列顺序、去重）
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

/// 将持久化字符串状态还原为领域层播放状态。
///
/// # 参数
/// - `value`：数据库中的状态字符串
///
/// # 返回值
/// - `PlaybackState`：解析后的播放状态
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

/// 将持久化字符串还原为循环模式。
///
/// # 参数
/// - `value`：数据库中的模式字符串
///
/// # 返回值
/// - `RepeatMode`：解析后的循环模式
fn parse_repeat_mode(value: &str) -> RepeatMode {
    match value {
        "one" => RepeatMode::One,
        "all" => RepeatMode::All,
        _ => RepeatMode::Off,
    }
}

/// 生成用于落盘的时间戳字符串。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `String`：当前时间戳字符串
fn current_timestamp_string() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs().to_string())
        .unwrap_or_else(|_| "0".to_string())
}

#[cfg(test)]
mod tests;
