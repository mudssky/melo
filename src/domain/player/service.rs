use std::sync::{
    Arc, Mutex as StdMutex,
    atomic::{AtomicBool, Ordering},
};

use tokio::sync::{Mutex, mpsc, watch};

use crate::core::error::{MeloError, MeloResult};
use crate::core::model::playback_mode::PlaybackMode;
use crate::core::model::playback_runtime::PlaybackRuntimeSnapshot;
use crate::core::model::player::{
    NowPlayingSong, PlaybackState, PlayerErrorInfo, PlayerSnapshot, QueueItem, RepeatMode,
};
use crate::domain::player::backend::{
    PlaybackBackend, PlaybackSessionHandle, PlaybackStartRequest,
};
use crate::domain::player::navigation::PlaybackNavigation;
use crate::domain::player::queue::PlayerQueue;
use crate::domain::player::runtime::{
    PlaybackRuntimeEvent, PlaybackRuntimeReceiver, PlaybackStopReason,
};
use crate::domain::player::session_store::PersistedPlayerSession;

/// 当前激活的单次播放会话。
struct ActivePlaybackSession {
    handle: Box<dyn PlaybackSessionHandle>,
}

/// 播放器内部会话状态，是唯一可写的播放器真相来源。
struct PlayerSession {
    playback_state: PlaybackState,
    queue: PlayerQueue,
    last_error: Option<PlayerErrorInfo>,
    version: u64,
    playback_generation: u64,
    position_seconds: Option<f64>,
    volume_percent: u8,
    muted: bool,
    repeat_mode: RepeatMode,
    shuffle_enabled: bool,
    shuffle_seed: u64,
    active_session: Option<ActivePlaybackSession>,
    backend_notice: Option<String>,
}

impl Default for PlayerSession {
    /// 构造空闲态播放器会话。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Self`：默认播放器会话
    fn default() -> Self {
        Self {
            playback_state: PlaybackState::Idle,
            queue: PlayerQueue::default(),
            last_error: None,
            version: 0,
            playback_generation: 0,
            position_seconds: None,
            volume_percent: 100,
            muted: false,
            repeat_mode: RepeatMode::Off,
            shuffle_enabled: false,
            shuffle_seed: 0,
            active_session: None,
            backend_notice: None,
        }
    }
}

/// 播放服务，负责维护播放器会话、协调后端并发布统一快照。
pub struct PlayerService {
    backend: Arc<dyn PlaybackBackend>,
    backend_name: &'static str,
    session: Mutex<PlayerSession>,
    snapshot_tx: watch::Sender<PlayerSnapshot>,
    runtime_binding_tx: mpsc::UnboundedSender<Option<PlaybackRuntimeReceiver>>,
    runtime_binding_rx: StdMutex<Option<mpsc::UnboundedReceiver<Option<PlaybackRuntimeReceiver>>>>,
    runtime_events_started: AtomicBool,
    /// 可选播放历史仓储；未安装时不写库。
    play_history:
        StdMutex<Option<Arc<crate::domain::library::play_history::PlayHistoryRepository>>>,
}

impl PlayerService {
    /// 创建新的播放服务。
    ///
    /// # 参数
    /// - `backend`：播放后端
    ///
    /// # 返回值
    /// - `Self`：播放服务
    pub fn new(backend: Arc<dyn PlaybackBackend>) -> Self {
        Self::new_with_notice(backend, None)
    }

    /// 创建带后端提示信息的播放服务。
    ///
    /// # 参数
    /// - `backend`：播放后端
    /// - `backend_notice`：需要对外暴露的后端提示信息
    ///
    /// # 返回值
    /// - `Self`：播放服务
    pub fn new_with_notice(
        backend: Arc<dyn PlaybackBackend>,
        backend_notice: Option<String>,
    ) -> Self {
        let session = PlayerSession {
            backend_notice,
            ..PlayerSession::default()
        };
        let backend_name = backend.backend_name();
        let (snapshot_tx, _snapshot_rx) =
            watch::channel(Self::snapshot_from_session(&session, backend_name));
        let (runtime_binding_tx, runtime_binding_rx) = mpsc::unbounded_channel();
        Self {
            backend,
            backend_name,
            session: Mutex::new(session),
            snapshot_tx,
            runtime_binding_tx,
            runtime_binding_rx: StdMutex::new(Some(runtime_binding_rx)),
            runtime_events_started: AtomicBool::new(false),
            play_history: StdMutex::new(None),
        }
    }

    /// 安装播放历史仓储（异步写入，失败仅日志）。
    ///
    /// # 参数
    /// - `repo`：播放历史仓储
    ///
    /// # 返回值
    /// - 无
    pub fn install_play_history(
        &self,
        repo: Arc<crate::domain::library::play_history::PlayHistoryRepository>,
    ) {
        if let Ok(mut guard) = self.play_history.lock() {
            *guard = Some(repo);
        }
    }

    /// 异步记录当前曲到播放历史（不阻塞切歌路径）。
    ///
    /// # 参数
    /// - `song_id`：歌曲 ID
    ///
    /// # 返回值
    /// - 无
    fn schedule_play_history(&self, song_id: i64) {
        if song_id <= 0 {
            return;
        }
        let repo = match self.play_history.lock() {
            Ok(guard) => guard.clone(),
            Err(_) => None,
        };
        let Some(repo) = repo else {
            return;
        };
        tokio::spawn(async move {
            if let Err(err) = repo.touch_play(song_id, Some("player")).await {
                tracing::warn!(error = %err, song_id, "play_history_record_failed");
            }
        });
    }

    /// 创建播放器快照订阅器。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `watch::Receiver<PlayerSnapshot>`：快照订阅器
    pub fn subscribe(&self) -> watch::Receiver<PlayerSnapshot> {
        self.snapshot_tx.subscribe()
    }

    /// 启动后端运行时事件消费循环。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - 无
    pub fn start_runtime_event_loop(self: &Arc<Self>) {
        if self.runtime_events_started.swap(true, Ordering::SeqCst) {
            return;
        }

        let Some(mut binding_rx) = self
            .runtime_binding_rx
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
        else {
            return;
        };
        let service = Arc::clone(self);
        tokio::spawn(async move {
            let mut active_listener: Option<tokio::task::JoinHandle<()>> = None;
            while let Some(binding) = binding_rx.recv().await {
                if let Some(task) = active_listener.take() {
                    task.abort();
                }

                if let Some(mut runtime_rx) = binding {
                    let listener_service = Arc::clone(&service);
                    active_listener = Some(tokio::spawn(async move {
                        while let Ok(event) = runtime_rx.recv().await {
                            listener_service.handle_runtime_event(event).await;
                        }
                    }));
                }
            }

            if let Some(task) = active_listener.take() {
                task.abort();
            }
        });

        let service = Arc::clone(self);
        tokio::spawn(async move {
            let receiver = {
                let session = service.session.lock().await;
                session
                    .active_session
                    .as_ref()
                    .map(|active| active.handle.subscribe_runtime_events())
            };
            service.bind_runtime_receiver(receiver);
        });
    }

    /// 启动播放进度轮询循环。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - 无
    pub fn start_progress_loop(self: &Arc<Self>) {
        let mut ticker = tokio::time::interval(std::time::Duration::from_millis(500));
        let service = Arc::clone(self);
        tokio::spawn(async move {
            loop {
                ticker.tick().await;
                let _ = service.refresh_progress_once().await;
            }
        });
    }

    /// 基于当前会话构造导航器。
    ///
    /// # 参数
    /// - `session`：播放器会话
    ///
    /// # 返回值
    /// - `PlaybackNavigation`：导航规则计算器
    fn navigation(session: &PlayerSession) -> PlaybackNavigation {
        if session.shuffle_enabled {
            PlaybackNavigation::shuffled(
                session.queue.len(),
                session.queue.current_index(),
                session.shuffle_seed,
            )
        } else {
            PlaybackNavigation::linear(session.queue.len(), session.queue.current_index())
        }
    }

    /// 计算当前会话应下发给后端的音量系数。
    ///
    /// # 参数
    /// - `session`：播放器会话
    ///
    /// # 返回值
    /// - `f32`：后端音量系数
    fn volume_factor(session: &PlayerSession) -> f32 {
        if session.muted {
            0.0
        } else {
            session.volume_percent as f32 / 100.0
        }
    }

    /// 向队列尾部追加一首歌，并返回最新快照。
    ///
    /// # 参数
    /// - `item`：待追加队列项
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub async fn append(&self, item: QueueItem) -> MeloResult<PlayerSnapshot> {
        let mut session = self.session.lock().await;
        session.queue.append(item);
        session.last_error = None;
        self.publish_locked(&mut session)
    }

    /// 在指定位置插入一首歌，并返回最新快照。
    ///
    /// # 参数
    /// - `index`：插入位置
    /// - `item`：待插入队列项
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub async fn insert(&self, index: usize, item: QueueItem) -> MeloResult<PlayerSnapshot> {
        let mut session = self.session.lock().await;
        session.queue.insert(index, item)?;
        session.last_error = None;
        self.publish_locked(&mut session)
    }

    /// 向尾部追加一首歌，保留旧接口兼容性。
    ///
    /// # 参数
    /// - `item`：待追加队列项
    ///
    /// # 返回值
    /// - `MeloResult<()>`：执行结果
    pub async fn enqueue(&self, item: QueueItem) -> MeloResult<()> {
        self.append(item).await.map(|_| ())
    }

    /// 一次性替换整个播放队列，并从指定索引开始播放。
    ///
    /// # 参数
    /// - `items`：新的完整队列项列表
    /// - `start_index`：开始播放的索引
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub async fn replace_queue(
        &self,
        items: Vec<QueueItem>,
        start_index: usize,
    ) -> MeloResult<PlayerSnapshot> {
        if items.is_empty() {
            return Err(MeloError::Message("queue is empty".to_string()));
        }
        if start_index >= items.len() {
            return Err(MeloError::Message("queue index out of range".to_string()));
        }

        let mut session = self.session.lock().await;
        session.queue = PlayerQueue::from_items(items, Some(start_index));
        session.playback_state = PlaybackState::Stopped;
        session.last_error = None;
        session.position_seconds = Some(0.0);
        drop(session);
        self.play().await
    }

    /// 启动播放；若当前未选中条目，则默认从队首开始。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub async fn play(&self) -> MeloResult<PlayerSnapshot> {
        let mut session = self.session.lock().await;
        if session.queue.is_empty() {
            return self.fail_locked(
                &mut session,
                "queue_empty",
                "queue is empty",
                MeloError::Message("queue is empty".to_string()),
            );
        }

        if session.queue.current_index().is_none() {
            let _ = session.queue.play_index(0)?;
        }

        let current = session
            .queue
            .current()
            .cloned()
            .ok_or_else(|| MeloError::Message("queue is empty".to_string()))?;
        let current_path = std::path::Path::new(&current.path);
        if !current_path.exists() {
            return self.fail_locked(
                &mut session,
                "track_file_missing",
                "track file is missing",
                MeloError::Message("track file is missing".to_string()),
            );
        }

        let generation = session.playback_generation + 1;
        let previous_active = session.active_session.take();
        let removed_active = previous_active.is_some();
        if let Some(active) = previous_active {
            let _ = active.handle.stop();
        }

        let handle = match self.backend.start_session(PlaybackStartRequest {
            path: current_path.to_path_buf(),
            generation,
            volume_factor: Self::volume_factor(&session),
        }) {
            Ok(handle) => handle,
            Err(err) => {
                let result =
                    self.fail_locked(&mut session, "backend_unavailable", &err.to_string(), err);
                drop(session);
                if removed_active {
                    self.bind_runtime_receiver(None);
                }
                return result;
            }
        };

        let runtime_receiver = Some(handle.subscribe_runtime_events());
        session.active_session = Some(ActivePlaybackSession { handle });
        session.playback_generation = generation;
        session.playback_state = PlaybackState::Playing;
        session.last_error = None;
        session.position_seconds = Some(0.0);
        let song_id = current.song_id;
        let snapshot = self.publish_locked(&mut session)?;
        drop(session);
        self.bind_runtime_receiver(runtime_receiver);
        self.schedule_play_history(song_id);
        Ok(snapshot)
    }

    /// 暂停当前播放。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub async fn pause(&self) -> MeloResult<PlayerSnapshot> {
        let mut session = self.session.lock().await;
        if session.playback_state != PlaybackState::Playing {
            return Ok(Self::snapshot_from_session(&session, self.backend_name));
        }

        if let Some(active) = session.active_session.as_ref() {
            active.handle.pause()?;
            if let Some(position) = active.handle.current_position() {
                session.position_seconds = Some(position.as_secs_f64());
            }
        }
        session.playback_state = PlaybackState::Paused;
        self.publish_locked(&mut session)
    }

    /// 在播放与暂停之间切换，其余状态退化为 `play`。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub async fn toggle(&self) -> MeloResult<PlayerSnapshot> {
        let state = self.session.lock().await.playback_state;
        match state {
            PlaybackState::Playing => self.pause().await,
            PlaybackState::Paused => self.resume().await,
            PlaybackState::Idle | PlaybackState::Stopped | PlaybackState::Error => {
                self.play().await
            }
        }
    }

    /// 恢复暂停中的播放。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub async fn resume(&self) -> MeloResult<PlayerSnapshot> {
        let mut session = self.session.lock().await;
        if session.playback_state != PlaybackState::Paused {
            return Ok(Self::snapshot_from_session(&session, self.backend_name));
        }

        if let Some(active) = session.active_session.as_ref() {
            active.handle.resume()?;
        }
        session.playback_state = PlaybackState::Playing;
        session.last_error = None;
        self.publish_locked(&mut session)
    }

    /// 停止当前播放，但保留队列与当前索引。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub async fn stop(&self) -> MeloResult<PlayerSnapshot> {
        let mut session = self.session.lock().await;
        let target_state = if session.queue.is_empty() {
            PlaybackState::Idle
        } else {
            PlaybackState::Stopped
        };

        if session.playback_state == target_state && session.active_session.is_none() {
            return Ok(Self::snapshot_from_session(&session, self.backend_name));
        }

        if let Some(active) = session.active_session.take() {
            active.handle.stop()?;
        }
        session.playback_state = target_state;
        session.position_seconds = session.queue.current().map(|_| 0.0);
        let snapshot = self.publish_locked(&mut session)?;
        drop(session);
        self.bind_runtime_receiver(None);
        Ok(snapshot)
    }

    /// 切换到下一首并尝试播放。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub async fn next(&self) -> MeloResult<PlayerSnapshot> {
        let mut session = self.session.lock().await;
        let Some(next_index) =
            Self::navigation(&session).next_index(session.repeat_mode, session.shuffle_enabled)
        else {
            return self.fail_locked(
                &mut session,
                "queue_no_next",
                "queue has no next item",
                MeloError::Message("queue has no next item".to_string()),
            );
        };
        let _ = session.queue.play_index(next_index)?;
        drop(session);
        self.play().await
    }

    /// 切换到上一首并尝试播放。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub async fn prev(&self) -> MeloResult<PlayerSnapshot> {
        let mut session = self.session.lock().await;
        let Some(prev_index) =
            Self::navigation(&session).prev_index(session.repeat_mode, session.shuffle_enabled)
        else {
            return self.fail_locked(
                &mut session,
                "queue_no_prev",
                "queue has no previous item",
                MeloError::Message("queue has no previous item".to_string()),
            );
        };
        let _ = session.queue.play_index(prev_index)?;
        drop(session);
        self.play().await
    }

    /// 切到下一首但**不**启动后端出声（Web 浏览器播放用）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub async fn skip_next(&self) -> MeloResult<PlayerSnapshot> {
        let next_index = {
            let session = self.session.lock().await;
            Self::navigation(&session)
                .next_index(session.repeat_mode, session.shuffle_enabled)
                .ok_or_else(|| MeloError::Message("queue has no next item".to_string()))?
        };
        self.select_index(next_index).await
    }

    /// 切到上一首但**不**启动后端出声（Web 浏览器播放用）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub async fn skip_prev(&self) -> MeloResult<PlayerSnapshot> {
        let prev_index = {
            let session = self.session.lock().await;
            Self::navigation(&session)
                .prev_index(session.repeat_mode, session.shuffle_enabled)
                .ok_or_else(|| MeloError::Message("queue has no previous item".to_string()))?
        };
        self.select_index(prev_index).await
    }

    /// 选择指定队列项并立即播放。
    ///
    /// # 参数
    /// - `index`：目标索引
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub async fn play_index(&self, index: usize) -> MeloResult<PlayerSnapshot> {
        let mut session = self.session.lock().await;
        session
            .queue
            .play_index(index)
            .map_err(|_| MeloError::Message("queue index out of range".to_string()))?;
        drop(session);
        self.play().await
    }

    /// 仅选择队列索引并更新 current，不启动后端出声。
    ///
    /// 供 Web 浏览器播放模式使用：队列权威仍在 daemon，真正解码由客户端 HTMLAudio + stream 完成。
    ///
    /// # 参数
    /// - `index`：目标索引
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照（playback 为 Paused，后端会话已停止）
    pub async fn select_index(&self, index: usize) -> MeloResult<PlayerSnapshot> {
        let mut session = self.session.lock().await;
        session
            .queue
            .play_index(index)
            .map_err(|_| MeloError::Message("queue index out of range".to_string()))?;

        if let Some(active) = session.active_session.take() {
            let _ = active.handle.stop();
        }
        // 不进入 Playing，避免服务器扬声器抢声；Web 端自行 stream 播放
        session.playback_state = PlaybackState::Paused;
        session.position_seconds = Some(0.0);
        session.last_error = None;
        let song_id = session.queue.current().map(|item| item.song_id);
        let snapshot = self.publish_locked(&mut session)?;
        drop(session);
        self.bind_runtime_receiver(None);
        if let Some(song_id) = song_id {
            self.schedule_play_history(song_id);
        }
        Ok(snapshot)
    }

    /// 清空整个播放队列，并将播放器重置为空闲态。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub async fn clear(&self) -> MeloResult<PlayerSnapshot> {
        let mut session = self.session.lock().await;
        session.queue.clear();
        session.playback_state = PlaybackState::Idle;
        session.last_error = None;
        session.position_seconds = None;
        if let Some(active) = session.active_session.take() {
            active.handle.stop()?;
        }
        let snapshot = self.publish_locked(&mut session)?;
        drop(session);
        self.bind_runtime_receiver(None);
        Ok(snapshot)
    }

    /// 删除指定队列项。
    ///
    /// # 参数
    /// - `index`：待删除索引
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub async fn remove(&self, index: usize) -> MeloResult<PlayerSnapshot> {
        let mut session = self.session.lock().await;
        let _ = session.queue.remove(index)?;
        if session.queue.is_empty() {
            session.playback_state = PlaybackState::Idle;
            session.position_seconds = None;
        }
        session.last_error = None;
        self.publish_locked(&mut session)
    }

    /// 移动指定队列项。
    ///
    /// # 参数
    /// - `from`：源索引
    /// - `to`：目标索引
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub async fn move_item(&self, from: usize, to: usize) -> MeloResult<PlayerSnapshot> {
        let mut session = self.session.lock().await;
        session.queue.move_item(from, to)?;
        session.last_error = None;
        self.publish_locked(&mut session)
    }

    /// 返回当前播放器快照。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `PlayerSnapshot`：当前快照
    pub async fn snapshot(&self) -> PlayerSnapshot {
        let session = self.session.lock().await;
        Self::snapshot_from_session(&session, self.backend_name)
    }

    /// 将当前播放器状态投影为轻量播放运行时快照。
    ///
    /// # 参数
    /// - `current_source_ref`：当前播放来源引用
    ///
    /// # 返回值
    /// - `PlaybackRuntimeSnapshot`：轻量播放运行时快照
    pub async fn runtime_snapshot(
        &self,
        current_source_ref: Option<String>,
    ) -> PlaybackRuntimeSnapshot {
        let snapshot = self.snapshot().await;
        PlaybackRuntimeSnapshot {
            generation: snapshot.version,
            playback_state: snapshot.playback_state.clone(),
            current_source_ref,
            current_song_id: snapshot.current_song.as_ref().map(|song| song.song_id),
            current_index: snapshot.queue_index,
            position_seconds: snapshot.position_seconds,
            duration_seconds: snapshot
                .current_song
                .as_ref()
                .and_then(|song| song.duration_seconds),
            playback_mode: Self::runtime_playback_mode(
                &snapshot.repeat_mode,
                snapshot.shuffle_enabled,
            ),
            volume_percent: snapshot.volume_percent,
            muted: snapshot.muted,
            last_error_code: snapshot.last_error.as_ref().map(|error| error.code.clone()),
        }
    }

    /// 导出当前播放器会话，用于持久化保存。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `PersistedPlayerSession`：可持久化的播放器会话
    pub async fn export_persisted_session(&self) -> PersistedPlayerSession {
        let session = self.session.lock().await;
        PersistedPlayerSession {
            playback_state: session.playback_state,
            queue_index: session.queue.current_index(),
            position_seconds: session.position_seconds,
            repeat_mode: session.repeat_mode,
            shuffle_enabled: session.shuffle_enabled,
            queue: session.queue.items().to_vec(),
        }
    }

    /// 恢复一份已经持久化的播放器会话。
    ///
    /// # 参数
    /// - `persisted`：待恢复的播放器会话
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：恢复后的最新快照
    pub async fn restore_persisted_session(
        &self,
        persisted: PersistedPlayerSession,
    ) -> MeloResult<PlayerSnapshot> {
        let mut session = self.session.lock().await;
        session.queue = PlayerQueue::from_items(persisted.queue, persisted.queue_index);
        session.position_seconds = if session.queue.current().is_some() {
            persisted.position_seconds
        } else {
            None
        };
        session.repeat_mode = persisted.repeat_mode;
        session.shuffle_enabled = persisted.shuffle_enabled;
        session.last_error = None;
        session.playback_state = match persisted.playback_state {
            PlaybackState::Playing | PlaybackState::Paused => PlaybackState::Stopped,
            other => other,
        };
        self.publish_locked(&mut session)
    }

    /// 设置播放器音量百分比。
    ///
    /// # 参数
    /// - `volume_percent`：目标音量百分比
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：更新后的最新快照
    pub async fn set_volume_percent(&self, volume_percent: u8) -> MeloResult<PlayerSnapshot> {
        let mut session = self.session.lock().await;
        let clamped = volume_percent.min(100);
        if session.volume_percent == clamped && !session.muted {
            return Ok(Self::snapshot_from_session(&session, self.backend_name));
        }

        session.volume_percent = clamped;
        session.muted = false;
        if let Some(active) = session.active_session.as_ref() {
            active.handle.set_volume(Self::volume_factor(&session))?;
        }
        self.publish_locked(&mut session)
    }

    /// 将播放器切换到静音状态。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：更新后的最新快照
    pub async fn mute(&self) -> MeloResult<PlayerSnapshot> {
        let mut session = self.session.lock().await;
        if session.muted {
            return Ok(Self::snapshot_from_session(&session, self.backend_name));
        }

        session.muted = true;
        if let Some(active) = session.active_session.as_ref() {
            active.handle.set_volume(0.0)?;
        }
        self.publish_locked(&mut session)
    }

    /// 取消播放器静音。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：更新后的最新快照
    pub async fn unmute(&self) -> MeloResult<PlayerSnapshot> {
        let mut session = self.session.lock().await;
        if !session.muted {
            return Ok(Self::snapshot_from_session(&session, self.backend_name));
        }

        session.muted = false;
        if let Some(active) = session.active_session.as_ref() {
            active.handle.set_volume(Self::volume_factor(&session))?;
        }
        self.publish_locked(&mut session)
    }

    /// 设置循环播放模式。
    ///
    /// # 参数
    /// - `repeat_mode`：目标循环模式
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：更新后的最新快照
    pub async fn set_repeat_mode(&self, repeat_mode: RepeatMode) -> MeloResult<PlayerSnapshot> {
        let mut session = self.session.lock().await;
        if session.repeat_mode == repeat_mode {
            return Ok(Self::snapshot_from_session(&session, self.backend_name));
        }

        session.repeat_mode = repeat_mode;
        self.publish_locked(&mut session)
    }

    /// 设置是否启用随机播放。
    ///
    /// # 参数
    /// - `enabled`：是否启用随机播放
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：更新后的最新快照
    pub async fn set_shuffle_enabled(&self, enabled: bool) -> MeloResult<PlayerSnapshot> {
        let mut session = self.session.lock().await;
        if session.shuffle_enabled == enabled {
            return Ok(Self::snapshot_from_session(&session, self.backend_name));
        }

        session.shuffle_enabled = enabled;
        if enabled {
            session.shuffle_seed = session.shuffle_seed.wrapping_add(1);
        }
        self.publish_locked(&mut session)
    }

    /// 跳转到指定播放位置（绝对秒数）。
    ///
    /// # 参数
    /// - `position_seconds`：目标绝对秒数；负数会被钳制为 0
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：更新后的最新快照
    pub async fn seek(&self, position_seconds: f64) -> MeloResult<PlayerSnapshot> {
        let mut session = self.session.lock().await;
        let Some(current) = session.queue.current().cloned() else {
            return Err(MeloError::Message(
                "cannot seek when no track is current".to_string(),
            ));
        };

        let mut target = position_seconds.max(0.0);
        if let Some(duration) = current.duration_seconds
            && duration > 0.0
        {
            target = target.min(duration);
        }

        if let Some(active) = session.active_session.as_ref() {
            active
                .handle
                .seek(std::time::Duration::from_secs_f64(target))?;
        }

        session.position_seconds = Some(target);
        session.last_error = None;
        self.publish_locked(&mut session)
    }

    /// 读取一次后端播放进度，并在有意义变化时发布新快照。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<Option<PlayerSnapshot>>`：发生有效进度变化时返回新快照
    pub async fn refresh_progress_once(&self) -> MeloResult<Option<PlayerSnapshot>> {
        let mut session = self.session.lock().await;
        if session.playback_state != PlaybackState::Playing {
            return Ok(None);
        }

        let Some(position) = session
            .active_session
            .as_ref()
            .and_then(|active| active.handle.current_position())
        else {
            return Ok(None);
        };
        let position_seconds = position.as_secs_f64();
        let changed = session
            .position_seconds
            .map(|previous| (previous - position_seconds).abs() >= 0.25)
            .unwrap_or(true);
        if !changed {
            return Ok(None);
        }

        session.position_seconds = Some(position_seconds);
        let snapshot = self.publish_locked(&mut session)?;
        Ok(Some(snapshot))
    }

    /// 处理后端推送的运行时事件。
    ///
    /// # 参数
    /// - `event`：后端上报的运行时事件
    ///
    /// # 返回值
    /// - 无
    async fn handle_runtime_event(&self, event: PlaybackRuntimeEvent) {
        match event {
            PlaybackRuntimeEvent::PlaybackStopped {
                generation,
                reason: PlaybackStopReason::NaturalEof,
            } => {
                let should_advance = {
                    let mut session = self.session.lock().await;
                    if session.playback_state != PlaybackState::Playing {
                        return;
                    }
                    if generation != session.playback_generation {
                        return;
                    }

                    match Self::navigation(&session)
                        .track_end_index(session.repeat_mode, session.shuffle_enabled)
                    {
                        Some(next_index) => {
                            let _ = session.queue.play_index(next_index);
                            session.active_session = None;
                            true
                        }
                        None => {
                            session.active_session = None;
                            session.playback_state = PlaybackState::Stopped;
                            session.last_error = None;
                            session.position_seconds = session.queue.current().map(|_| 0.0);
                            let _ = self.publish_locked(&mut session);
                            false
                        }
                    }
                };

                self.bind_runtime_receiver(None);
                if should_advance {
                    let _ = self.play().await;
                }
            }
            PlaybackRuntimeEvent::PlaybackStopped {
                generation,
                reason: PlaybackStopReason::UserStop | PlaybackStopReason::UserClosedBackend,
            } => {
                let mut session = self.session.lock().await;
                if generation != session.playback_generation {
                    return;
                }

                session.active_session = None;
                session.playback_state = PlaybackState::Stopped;
                session.last_error = None;
                session.position_seconds = session.queue.current().map(|_| 0.0);
                let _ = self.publish_locked(&mut session);
                drop(session);
                self.bind_runtime_receiver(None);
            }
            PlaybackRuntimeEvent::PlaybackStopped {
                generation,
                reason: PlaybackStopReason::BackendAborted,
            } => {
                let mut session = self.session.lock().await;
                if generation != session.playback_generation {
                    return;
                }

                session.active_session = None;
                let _ = self.fail_locked(
                    &mut session,
                    "backend_aborted",
                    "backend aborted unexpectedly",
                    MeloError::Message("backend aborted unexpectedly".to_string()),
                );
                drop(session);
                self.bind_runtime_receiver(None);
            }
        }
    }

    /// 将新的运行时事件订阅器绑定到后台监听任务。
    ///
    /// # 参数
    /// - `receiver`：新的运行时事件订阅器；`None` 表示解除当前绑定
    ///
    /// # 返回值
    /// - 无
    fn bind_runtime_receiver(&self, receiver: Option<PlaybackRuntimeReceiver>) {
        if !self.runtime_events_started.load(Ordering::SeqCst) {
            return;
        }
        let _ = self.runtime_binding_tx.send(receiver);
    }

    /// 根据内部会话生成对外快照。
    ///
    /// # 参数
    /// - `session`：播放器会话
    ///
    /// # 返回值
    /// - `PlayerSnapshot`：对外快照
    fn snapshot_from_session(session: &PlayerSession, backend_name: &str) -> PlayerSnapshot {
        let current_song = session.queue.current().map(|item| NowPlayingSong {
            song_id: item.song_id,
            title: item.title.clone(),
            duration_seconds: item.duration_seconds,
        });
        let navigation = Self::navigation(session);
        PlayerSnapshot {
            backend_name: backend_name.to_string(),
            backend_notice: session.backend_notice.clone(),
            playback_state: session.playback_state.as_str().to_string(),
            queue_preview: session
                .queue
                .items()
                .iter()
                .map(|item| item.title.clone())
                .collect(),
            current_song: current_song.clone(),
            queue_len: session.queue.len(),
            queue_index: session.queue.current_index(),
            has_next: navigation
                .next_index(session.repeat_mode, session.shuffle_enabled)
                .is_some(),
            has_prev: navigation
                .prev_index(session.repeat_mode, session.shuffle_enabled)
                .is_some(),
            last_error: session.last_error.clone(),
            version: session.version,
            position_seconds: session.position_seconds,
            position_fraction: match (
                session.position_seconds,
                current_song.as_ref().and_then(|item| item.duration_seconds),
            ) {
                (Some(position), Some(duration)) if duration > 0.0 => {
                    Some((position / duration).min(1.0))
                }
                _ => None,
            },
            volume_percent: session.volume_percent,
            muted: session.muted,
            repeat_mode: session.repeat_mode.as_str().to_string(),
            shuffle_enabled: session.shuffle_enabled,
        }
    }

    /// 在持锁状态下递增版本并广播最新快照。
    ///
    /// # 参数
    /// - `session`：播放器会话
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    fn publish_locked(&self, session: &mut PlayerSession) -> MeloResult<PlayerSnapshot> {
        session.version += 1;
        let snapshot = Self::snapshot_from_session(session, self.backend_name);
        self.snapshot_tx.send_replace(snapshot.clone());
        Ok(snapshot)
    }

    /// 在持锁状态下记录错误、发布快照并返回失败。
    ///
    /// # 参数
    /// - `session`：播放器会话
    /// - `code`：稳定错误码
    /// - `message`：错误信息
    /// - `err`：原始错误
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：总是返回错误
    fn fail_locked(
        &self,
        session: &mut PlayerSession,
        code: &str,
        message: &str,
        err: MeloError,
    ) -> MeloResult<PlayerSnapshot> {
        session.playback_state = PlaybackState::Error;
        session.last_error = Some(PlayerErrorInfo {
            code: code.to_string(),
            message: message.to_string(),
        });
        let _ = self.publish_locked(session)?;
        Err(err)
    }

    /// 根据旧快照字段推断轻量运行时使用的播放模式。
    ///
    /// # 参数
    /// - `repeat_mode`：旧播放器快照中的循环模式
    /// - `shuffle_enabled`：旧播放器快照中的随机播放开关
    ///
    /// # 返回值
    /// - `PlaybackMode`：推断出的播放模式
    fn runtime_playback_mode(repeat_mode: &str, shuffle_enabled: bool) -> PlaybackMode {
        if shuffle_enabled {
            PlaybackMode::Shuffle
        } else {
            match repeat_mode {
                "one" => PlaybackMode::RepeatOne,
                _ => PlaybackMode::Ordered,
            }
        }
    }
}

#[cfg(test)]
mod tests;
