use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::core::error::{MeloError, MeloResult};
use crate::core::model::player::{
    NowPlayingSong, PlaybackState, PlayerSnapshot, QueueItem, RepeatMode,
};
use crate::domain::player::navigation::PlaybackNavigation;
use crate::domain::player::queue::PlayerQueue;

/// 单客户端私人播放会话（浏览器 local 域，内存一期）。
#[derive(Debug, Clone)]
pub struct ClientPlaybackSession {
    /// 客户端标识（UUID 字符串）。
    pub client_id: String,
    /// 私人队列。
    queue: PlayerQueue,
    /// 循环模式。
    repeat_mode: RepeatMode,
    /// 是否随机。
    shuffle_enabled: bool,
    /// 随机顺序种子。
    shuffle_seed: u64,
    /// 快照版本。
    version: u64,
    /// 最近访问时间（TTL）。
    updated_at: Instant,
}

impl ClientPlaybackSession {
    /// 创建空会话。
    ///
    /// # 参数
    /// - `client_id`：客户端 ID
    ///
    /// # 返回值
    /// - `Self`：空会话
    fn new(client_id: String) -> Self {
        Self {
            client_id,
            queue: PlayerQueue::default(),
            repeat_mode: RepeatMode::Off,
            shuffle_enabled: false,
            shuffle_seed: 0,
            version: 0,
            updated_at: Instant::now(),
        }
    }

    /// 触摸更新时间并递增版本。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - 无
    fn touch(&mut self) {
        self.updated_at = Instant::now();
        self.version = self.version.saturating_add(1);
    }

    /// 构造导航器。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `PlaybackNavigation`：导航规则
    fn navigation(&self) -> PlaybackNavigation {
        if self.shuffle_enabled {
            PlaybackNavigation::shuffled(
                self.queue.len(),
                self.queue.current_index(),
                self.shuffle_seed,
            )
        } else {
            PlaybackNavigation::linear(self.queue.len(), self.queue.current_index())
        }
    }

    /// 生成对外快照（client 域永不出声，状态为 idle/paused）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `PlayerSnapshot`：客户端快照
    pub fn snapshot(&self) -> PlayerSnapshot {
        let current_song = self.queue.current().map(|item| NowPlayingSong {
            song_id: item.song_id,
            title: item.title.clone(),
            duration_seconds: item.duration_seconds,
        });
        let navigation = self.navigation();
        let playback_state = if self.queue.is_empty() {
            PlaybackState::Idle
        } else {
            // 浏览器自播：daemon 侧仅保留选中态，不进入 Playing。
            PlaybackState::Paused
        };
        PlayerSnapshot {
            backend_name: "client".to_string(),
            backend_notice: None,
            playback_state: playback_state.as_str().to_string(),
            queue_preview: self
                .queue
                .items()
                .iter()
                .map(|item| item.title.clone())
                .collect(),
            current_song: current_song.clone(),
            queue_len: self.queue.len(),
            queue_index: self.queue.current_index(),
            has_next: navigation
                .next_index(self.repeat_mode, self.shuffle_enabled)
                .is_some(),
            has_prev: navigation
                .prev_index(self.repeat_mode, self.shuffle_enabled)
                .is_some(),
            last_error: None,
            version: self.version,
            position_seconds: if self.queue.current().is_some() {
                Some(0.0)
            } else {
                None
            },
            position_fraction: None,
            volume_percent: 100,
            muted: false,
            repeat_mode: self.repeat_mode.as_str().to_string(),
            shuffle_enabled: self.shuffle_enabled,
        }
    }
}

/// 多客户端会话注册表（内存 + TTL + 容量上限）。
#[derive(Debug)]
pub struct ClientSessionRegistry {
    sessions: Mutex<HashMap<String, ClientPlaybackSession>>,
    /// 空闲 TTL。
    ttl: Duration,
    /// 最大会话数（LRU 淘汰最旧）。
    max_sessions: usize,
}

impl Default for ClientSessionRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl ClientSessionRegistry {
    /// 使用默认 TTL（24h）与容量（100）构造注册表。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Self`：注册表
    pub fn new() -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
            ttl: Duration::from_secs(24 * 60 * 60),
            max_sessions: 100,
        }
    }

    /// 使用自定义 TTL/容量构造（测试用）。
    ///
    /// # 参数
    /// - `ttl`：空闲超时
    /// - `max_sessions`：最大会话数
    ///
    /// # 返回值
    /// - `Self`：注册表
    pub fn with_limits(ttl: Duration, max_sessions: usize) -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
            ttl,
            max_sessions: max_sessions.max(1),
        }
    }

    /// 清理过期会话并在超限时淘汰最旧项。
    ///
    /// # 参数
    /// - `sessions`：可变会话表
    ///
    /// # 返回值
    /// - 无
    fn maintain_locked(&self, sessions: &mut HashMap<String, ClientPlaybackSession>) {
        let now = Instant::now();
        sessions.retain(|_, session| now.duration_since(session.updated_at) <= self.ttl);
        while sessions.len() >= self.max_sessions {
            let oldest = sessions
                .iter()
                .min_by_key(|(_, session)| session.updated_at)
                .map(|(id, _)| id.clone());
            if let Some(id) = oldest {
                sessions.remove(&id);
            } else {
                break;
            }
        }
    }

    /// 获取或创建客户端会话（内部持锁）。
    ///
    /// # 参数
    /// - `client_id`：客户端 ID
    /// - `f`：对会话的变更闭包
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：变更后快照
    fn with_session_mut<F>(&self, client_id: &str, f: F) -> MeloResult<PlayerSnapshot>
    where
        F: FnOnce(&mut ClientPlaybackSession) -> MeloResult<()>,
    {
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| MeloError::Message("client_session_lock_poisoned".to_string()))?;
        self.maintain_locked(&mut sessions);
        if !sessions.contains_key(client_id) {
            // 新建前再确保容量。
            self.maintain_locked(&mut sessions);
            while sessions.len() >= self.max_sessions {
                let oldest = sessions
                    .iter()
                    .min_by_key(|(_, session)| session.updated_at)
                    .map(|(id, _)| id.clone());
                if let Some(id) = oldest {
                    sessions.remove(&id);
                } else {
                    break;
                }
            }
            sessions.insert(
                client_id.to_string(),
                ClientPlaybackSession::new(client_id.to_string()),
            );
        }
        let session = sessions
            .get_mut(client_id)
            .ok_or_else(|| MeloError::Message("client_session_missing".to_string()))?;
        f(session)?;
        session.touch();
        Ok(session.snapshot())
    }

    /// 读取客户端快照（不存在则返回空会话快照并创建）。
    ///
    /// # 参数
    /// - `client_id`：客户端 ID
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：快照
    pub fn snapshot(&self, client_id: &str) -> MeloResult<PlayerSnapshot> {
        self.with_session_mut(client_id, |_| Ok(()))
    }

    /// 追加队列项。
    ///
    /// # 参数
    /// - `client_id`：客户端 ID
    /// - `item`：队列项
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub fn append(&self, client_id: &str, item: QueueItem) -> MeloResult<PlayerSnapshot> {
        self.with_session_mut(client_id, |session| {
            session.queue.append(item);
            Ok(())
        })
    }

    /// 插入队列项。
    ///
    /// # 参数
    /// - `client_id`：客户端 ID
    /// - `index`：插入位置
    /// - `item`：队列项
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub fn insert(
        &self,
        client_id: &str,
        index: usize,
        item: QueueItem,
    ) -> MeloResult<PlayerSnapshot> {
        self.with_session_mut(client_id, |session| session.queue.insert(index, item))
    }

    /// 清空私人队列。
    ///
    /// # 参数
    /// - `client_id`：客户端 ID
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub fn clear(&self, client_id: &str) -> MeloResult<PlayerSnapshot> {
        self.with_session_mut(client_id, |session| {
            session.queue.clear();
            Ok(())
        })
    }

    /// 删除队列项。
    ///
    /// # 参数
    /// - `client_id`：客户端 ID
    /// - `index`：索引
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub fn remove(&self, client_id: &str, index: usize) -> MeloResult<PlayerSnapshot> {
        self.with_session_mut(client_id, |session| {
            session.queue.remove(index)?;
            Ok(())
        })
    }

    /// 移动队列项。
    ///
    /// # 参数
    /// - `client_id`：客户端 ID
    /// - `from`：源索引
    /// - `to`：目标索引
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub fn move_item(&self, client_id: &str, from: usize, to: usize) -> MeloResult<PlayerSnapshot> {
        self.with_session_mut(client_id, |session| session.queue.move_item(from, to))
    }

    /// 选择索引（不出声）。
    ///
    /// # 参数
    /// - `client_id`：客户端 ID
    /// - `index`：目标索引
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub fn select_index(&self, client_id: &str, index: usize) -> MeloResult<PlayerSnapshot> {
        self.with_session_mut(client_id, |session| {
            session.queue.play_index(index)?;
            Ok(())
        })
    }

    /// 跳到下一首索引（不出声）。
    ///
    /// # 参数
    /// - `client_id`：客户端 ID
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub fn skip_next(&self, client_id: &str) -> MeloResult<PlayerSnapshot> {
        self.with_session_mut(client_id, |session| {
            let next = session
                .navigation()
                .next_index(session.repeat_mode, session.shuffle_enabled)
                .ok_or_else(|| MeloError::Message("queue has no next item".to_string()))?;
            session.queue.play_index(next)?;
            Ok(())
        })
    }

    /// 跳到上一首索引（不出声）。
    ///
    /// # 参数
    /// - `client_id`：客户端 ID
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub fn skip_prev(&self, client_id: &str) -> MeloResult<PlayerSnapshot> {
        self.with_session_mut(client_id, |session| {
            let prev = session
                .navigation()
                .prev_index(session.repeat_mode, session.shuffle_enabled)
                .ok_or_else(|| MeloError::Message("queue has no previous item".to_string()))?;
            session.queue.play_index(prev)?;
            Ok(())
        })
    }

    /// 设置循环模式。
    ///
    /// # 参数
    /// - `client_id`：客户端 ID
    /// - `repeat_mode`：循环模式
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub fn set_repeat_mode(
        &self,
        client_id: &str,
        repeat_mode: RepeatMode,
    ) -> MeloResult<PlayerSnapshot> {
        self.with_session_mut(client_id, |session| {
            session.repeat_mode = repeat_mode;
            Ok(())
        })
    }

    /// 设置随机开关。
    ///
    /// # 参数
    /// - `client_id`：客户端 ID
    /// - `enabled`：是否随机
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub fn set_shuffle_enabled(
        &self,
        client_id: &str,
        enabled: bool,
    ) -> MeloResult<PlayerSnapshot> {
        self.with_session_mut(client_id, |session| {
            if enabled && !session.shuffle_enabled {
                session.shuffle_seed = session
                    .updated_at
                    .elapsed()
                    .as_nanos()
                    .wrapping_add(session.version as u128)
                    as u64;
            }
            session.shuffle_enabled = enabled;
            Ok(())
        })
    }

    /// 返回当前会话数量（测试/观测）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `usize`：会话数
    pub fn session_count(&self) -> usize {
        self.sessions
            .lock()
            .map(|sessions| sessions.len())
            .unwrap_or(0)
    }

    /// 返回指定客户端当前队列项列表（测试断言用）。
    ///
    /// # 参数
    /// - `client_id`：客户端 ID
    ///
    /// # 返回值
    /// - `Vec<QueueItem>`：队列副本
    pub fn queue_items(&self, client_id: &str) -> Vec<QueueItem> {
        self.sessions
            .lock()
            .ok()
            .and_then(|sessions| {
                sessions
                    .get(client_id)
                    .map(|session| session.queue.items().to_vec())
            })
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests;
