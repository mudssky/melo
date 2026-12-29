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
    queue_generation: u64,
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
            queue_generation: 0,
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
    shutdown_tx: watch::Sender<bool>,
    tasks: StdMutex<Vec<tokio::task::JoinHandle<()>>>,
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
            shutdown_tx: watch::channel(false).0,
            tasks: StdMutex::new(Vec::new()),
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
        self.spawn_task(async move {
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
        // 在同一个任务内切换订阅，避免 EOF 续播时用新绑定取消正在切歌的旧监听任务。
        let service = Arc::downgrade(self);
        let mut shutdown = self.shutdown_tx.subscribe();
        self.spawn_task(async move {
            let mut receiver = {
                let Some(service) = service.upgrade() else {
                    return;
                };
                let session = service.session.lock().await;
                session
                    .active_session
                    .as_ref()
                    .map(|s| s.handle.subscribe_runtime_events())
            };
            loop {
                tokio::select! {
                    biased;
                    _ = shutdown.changed() => break,
                    binding = binding_rx.recv() => {
                        let Some(new_rx) = binding else { break };
                        receiver = new_rx;
                    }
                    event = async {
                        match &mut receiver {
                            Some(rx) => rx.recv().await,
                            None => std::future::pending().await,
                        }
                    } => match event {
                        Ok(event) => {
                            let Some(service) = service.upgrade() else { break };
                            service.handle_runtime_event(event).await;
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => receiver = None,
                    },
                }
            }
        });
    }

    /// 启动播放进度轮询；宿主被释放或关停时退出。
    pub fn start_progress_loop(self: &Arc<Self>) {
        let mut ticker = tokio::time::interval(std::time::Duration::from_millis(500));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let service = Arc::downgrade(self);
        let mut shutdown = self.shutdown_tx.subscribe();
        self.spawn_task(async move {
            loop {
                tokio::select! {
                    _ = shutdown.changed() => break,
                    _ = ticker.tick() => {
                        let Some(service) = service.upgrade() else { break };
                        let _ = service.refresh_progress_once().await;
                    }
                }
            }
        });
    }

    fn spawn_task(&self, future: impl Future<Output = ()> + Send + 'static) {
        let mut tasks = self.tasks.lock().unwrap_or_else(|err| err.into_inner());
        if !*self.shutdown_tx.borrow() {
            tasks.retain(|task| !task.is_finished());
            tasks.push(tokio::spawn(future));
        }
    }

    /// 关停进度和事件任务，等待播放历史写入；保留最后一次会话状态供退出落盘。
    pub async fn shutdown(&self) {
        self.shutdown_tx.send_replace(true);
        {
            let mut session = self.session.lock().await;
            if let Some(active) = session.active_session.take() {
                if let Some(pos) = active.handle.current_position() {
                    session.position_seconds = Some(pos.as_secs_f64());
                }
                let _ = active.handle.stop();
            }
        }
        let tasks = std::mem::take(&mut *self.tasks.lock().unwrap_or_else(|err| err.into_inner()));
        for task in tasks {
            if let Err(err) = task.await {
                tracing::warn!(error = %err, "player_background_task_failed");
            }
        }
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
        self.append_batch(vec![item]).await
    }

    /// 一次性追加多首歌曲，只发布一次快照。
    pub async fn append_batch(&self, items: Vec<QueueItem>) -> MeloResult<PlayerSnapshot> {
        let mut session = self.session.lock().await;
        self.append_locked(&mut session, items)
    }

    /// 在锁内核对队列来源再批量追加；返回 false 表示旧目录的补扫已失效。
    pub async fn append_if_generation(
        &self,
        generation: u64,
        items: Vec<QueueItem>,
    ) -> MeloResult<bool> {
        let mut session = self.session.lock().await;
        if session.queue_generation != generation || *self.shutdown_tx.borrow() {
            return Ok(false);
        }
        self.append_locked(&mut session, items)?;
        Ok(true)
    }

    fn append_locked(
        &self,
        session: &mut PlayerSession,
        items: Vec<QueueItem>,
    ) -> MeloResult<PlayerSnapshot> {
        if items.is_empty() {
            return Ok(Self::snapshot_from_session(session, self.backend_name));
        }
        for item in items {
            session.queue.append(item);
        }
        session.last_error = None;
        self.publish_locked(session)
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
        self.insert_batch(index, vec![item]).await
    }

    /// 原子插入多首歌曲，保留输入顺序并仅发布一次快照。
    pub async fn insert_batch(
        &self,
        index: usize,
        items: Vec<QueueItem>,
    ) -> MeloResult<PlayerSnapshot> {
        let mut session = self.session.lock().await;
        session.queue.insert_batch(index, items)?;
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
        self.replace_queue_with_generation(items, start_index)
            .await
            .map(|(snapshot, _)| snapshot)
    }

    /// 原子替换并启动队列，返回队列代次供目录补扫使用；切歌和进度变化不会使代次失效。
    pub async fn replace_queue_with_generation(
        &self,
        items: Vec<QueueItem>,
        start_index: usize,
    ) -> MeloResult<(PlayerSnapshot, u64)> {
        if items.is_empty() {
            return Err(MeloError::Message("queue is empty".to_string()));
        }
        if start_index >= items.len() {
            return Err(MeloError::Message("queue index out of range".to_string()));
        }

        let mut session = self.session.lock().await;
        session.queue_generation = session.queue_generation.wrapping_add(1);
        session.queue = PlayerQueue::from_items(items, Some(start_index));
        session.playback_state = PlaybackState::Stopped;
        session.last_error = None;
        session.position_seconds = Some(0.0);
        let snapshot = self.start_locked(&mut session)?;
        Ok((snapshot, session.queue_generation))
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
        if session.playback_state == PlaybackState::Paused {
            return self.resume_locked(&mut session);
        }
        self.start_locked(&mut session)
    }

    // 切歌、队列替换和 EOF 共用同一临界区，防止先改索引再重新加锁播放时串曲。
    fn start_locked(&self, session: &mut PlayerSession) -> MeloResult<PlayerSnapshot> {
        if *self.shutdown_tx.borrow() {
            return Err(MeloError::Message("player_shutting_down".to_string()));
        }
        if session.queue.is_empty() {
            return self.fail_locked(
                session,
                "queue_empty",
                "queue is empty",
                MeloError::Message("queue is empty".to_string()),
            );
        }
        if session.queue.current_index().is_none() {
            session.queue.play_index(0)?;
        }
        let current = session
            .queue
            .current()
            .cloned()
            .ok_or_else(|| MeloError::Message("queue is empty".to_string()))?;
        if let Some(active) = session.active_session.take() {
            active.handle.stop()?;
            self.bind_runtime_receiver(None);
        }
        let generation = session.playback_generation.wrapping_add(1);
        let request = PlaybackStartRequest {
            path: current.path.into(),
            generation,
            volume_factor: Self::volume_factor(session),
        };
        let handle = match backend_io(|| {
            if !request.path.is_file() {
                return Err(MeloError::Message("track file is missing".to_string()));
            }
            self.backend.start_session(request)
        }) {
            Ok(handle) => handle,
            Err(err) => {
                let code = if err.to_string() == "track file is missing" {
                    "track_file_missing"
                } else {
                    "backend_unavailable"
                };
                return self.fail_locked(session, code, &err.to_string(), err);
            }
        };
        self.bind_runtime_receiver(Some(handle.subscribe_runtime_events()));
        session.active_session = Some(ActivePlaybackSession { handle });
        session.playback_generation = generation;
        session.playback_state = PlaybackState::Playing;
        session.last_error = None;
        session.position_seconds = Some(0.0);
        self.schedule_play_history(current.song_id);
        self.publish_locked(session)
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
        self.pause_locked(&mut session)
    }

    fn pause_locked(&self, session: &mut PlayerSession) -> MeloResult<PlayerSnapshot> {
        if session.playback_state != PlaybackState::Playing {
            return Ok(Self::snapshot_from_session(session, self.backend_name));
        }

        if let Some(active) = session.active_session.as_ref() {
            active.handle.pause()?;
            if let Some(position) = active.handle.current_position() {
                session.position_seconds = Some(position.as_secs_f64());
            }
        }
        session.playback_state = PlaybackState::Paused;
        self.publish_locked(session)
    }

    /// 在播放与暂停之间切换，其余状态退化为 `play`。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub async fn toggle(&self) -> MeloResult<PlayerSnapshot> {
        let mut session = self.session.lock().await;
        match session.playback_state {
            PlaybackState::Playing => self.pause_locked(&mut session),
            PlaybackState::Paused => self.resume_locked(&mut session),
            _ => self.start_locked(&mut session),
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
        self.resume_locked(&mut session)
    }

    fn resume_locked(&self, session: &mut PlayerSession) -> MeloResult<PlayerSnapshot> {
        if session.playback_state != PlaybackState::Paused {
            return Ok(Self::snapshot_from_session(session, self.backend_name));
        }
        let Some(active) = session.active_session.as_ref() else {
            // 静默选曲对外仍展示 paused，但此时尚未创建播放会话。
            return self.start_locked(session);
        };
        active.handle.resume()?;
        session.playback_state = PlaybackState::Playing;
        session.last_error = None;
        self.publish_locked(session)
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
        let next_index = Self::navigation(&session)
            .next_index(session.repeat_mode, session.shuffle_enabled)
            .ok_or_else(|| MeloError::Message("queue has no next item".to_string()))?;
        let _ = session.queue.play_index(next_index)?;
        self.start_locked(&mut session)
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
        let prev_index = Self::navigation(&session)
            .prev_index(session.repeat_mode, session.shuffle_enabled)
            .ok_or_else(|| MeloError::Message("queue has no previous item".to_string()))?;
        let _ = session.queue.play_index(prev_index)?;
        self.start_locked(&mut session)
    }

    /// 切到下一首但**不**启动后端出声（Web 浏览器播放用）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub async fn skip_next(&self) -> MeloResult<PlayerSnapshot> {
        let mut session = self.session.lock().await;
        let index = Self::navigation(&session)
            .next_index(session.repeat_mode, session.shuffle_enabled)
            .ok_or_else(|| MeloError::Message("queue has no next item".to_string()))?;
        self.select_locked(&mut session, index)
    }

    /// 切到上一首但**不**启动后端出声（Web 浏览器播放用）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：最新快照
    pub async fn skip_prev(&self) -> MeloResult<PlayerSnapshot> {
        let mut session = self.session.lock().await;
        let index = Self::navigation(&session)
            .prev_index(session.repeat_mode, session.shuffle_enabled)
            .ok_or_else(|| MeloError::Message("queue has no previous item".to_string()))?;
        self.select_locked(&mut session, index)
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
        self.start_locked(&mut session)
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
        self.select_locked(&mut session, index)
    }

    fn select_locked(
        &self,
        session: &mut PlayerSession,
        index: usize,
    ) -> MeloResult<PlayerSnapshot> {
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
        let snapshot = self.publish_locked(session)?;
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
        session.queue_generation = session.queue_generation.wrapping_add(1);
        session.queue.clear();
        session.playback_state = PlaybackState::Idle;
        session.last_error = None;
        session.position_seconds = None;
        if let Some(active) = session.active_session.take() {
            active.handle.stop()?;
        }
        let snapshot = self.publish_locked(&mut session)?;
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
        let removing_current = session.queue.current_index() == Some(index);
        if removing_current && let Some(active) = session.active_session.take() {
            active.handle.stop()?;
            self.bind_runtime_receiver(None);
        }
        session.queue.remove(index)?;
        if removing_current {
            session.playback_state = PlaybackState::Stopped;
            session.position_seconds = Some(0.0);
        }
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
        if let Some(active) = session.active_session.take() {
            active.handle.stop()?;
            self.bind_runtime_receiver(None);
        }
        session.queue_generation = session.queue_generation.wrapping_add(1);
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
        self.seek_with(|_| Ok(position_seconds)).await
    }

    /// 在切歌锁内基于实际位置解算相对跳转，只提交解码器确认的位置。
    pub async fn seek_with(
        &self,
        resolve: impl FnOnce(f64) -> MeloResult<f64>,
    ) -> MeloResult<PlayerSnapshot> {
        let mut session = self.session.lock().await;
        let Some(current) = session.queue.current() else {
            return Err(MeloError::Message(
                "cannot seek when no track is current".to_string(),
            ));
        };
        let mut target = resolve(session.position_seconds.unwrap_or_default())?;
        if !target.is_finite() {
            return Err(MeloError::Message("invalid seek target".to_string()));
        }
        target = target.max(0.0);
        if let Some(duration) = current.duration_seconds
            && duration > 0.0
        {
            target = target.min(duration);
        }
        let position = std::time::Duration::try_from_secs_f64(target)
            .map_err(|_| MeloError::Message("invalid seek target".to_string()))?;
        if let Some(active) = session.active_session.as_ref() {
            target = backend_io(|| active.handle.seek_confirmed(position))?.as_secs_f64();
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
        let PlaybackRuntimeEvent::PlaybackStopped { generation, reason } = event;
        let mut session = self.session.lock().await;
        if generation != session.playback_generation || session.active_session.is_none() {
            return;
        }
        session.active_session = None;
        self.bind_runtime_receiver(None);
        if reason == PlaybackStopReason::BackendAborted {
            let _ = self.fail_locked(
                &mut session,
                "backend_aborted",
                "backend aborted unexpectedly",
                MeloError::Message("backend aborted unexpectedly".to_string()),
            );
            return;
        }
        if reason == PlaybackStopReason::NaturalEof
            && session.playback_state == PlaybackState::Playing
            && let Some(index) = Self::navigation(&session)
                .track_end_index(session.repeat_mode, session.shuffle_enabled)
        {
            let _ = session.queue.play_index(index);
            let _ = self.start_locked(&mut session);
            return;
        }
        session.playback_state = PlaybackState::Stopped;
        session.last_error = None;
        session.position_seconds = session.queue.current().map(|_| 0.0);
        let _ = self.publish_locked(&mut session);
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

// 原生后端打开文件/设备和等待解码线程确认均属同步操作；守住事务边界的同时让出 Tokio worker。
// 单线程运行时没有可交接的 worker，保留同步后端兼容路径（如测试替身）。
fn backend_io<R>(op: impl FnOnce() -> R) -> R {
    if tokio::runtime::Handle::try_current()
        .is_ok_and(|handle| handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread)
    {
        tokio::task::block_in_place(op)
    } else {
        op()
    }
}

#[cfg(test)]
mod tests;
