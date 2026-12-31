use std::net::SocketAddr;
use std::sync::Arc;

use sysinfo::{Pid, System};
use tokio::sync::watch;
use uuid::Uuid;

use crate::core::config::settings::Settings;
use crate::core::error::MeloResult;
use crate::core::model::playback_runtime::ClientBootstrapSnapshot;
use crate::domain::events::EventBus;

use crate::domain::library::service::LibraryService;
use crate::domain::player::backend::{NoopBackend, PlaybackBackend};
use crate::domain::player::factory;
use crate::domain::player::service::PlayerService;
use crate::domain::player::session_store::PlayerSessionStore;
use crate::domain::playlist::service::PlaylistService;
use crate::domain::plugin::PluginRegistry;

/// daemon 运行时元数据。
#[derive(Debug, Clone)]
pub struct DaemonRuntimeMeta {
    /// 当前实例 ID。
    pub instance_id: String,
    /// 当前进程 ID。
    pub pid: u32,
    /// 启动时间。
    pub started_at: String,
    /// 当前版本。
    pub version: String,
    /// 当前后端名。
    pub backend: String,
    /// 固定日志文件路径。
    pub log_path: String,
}

impl DaemonRuntimeMeta {
    /// 为生产 daemon 生成运行时元数据。
    ///
    /// # 参数
    /// - `backend`：后端名称
    ///
    /// # 返回值
    /// - `MeloResult<Self>`：运行时元数据
    pub fn live(backend: &str) -> MeloResult<Self> {
        let paths = crate::daemon::registry::runtime_paths()?;
        Ok(Self {
            instance_id: format!("instance-{}", Uuid::new_v4()),
            pid: std::process::id(),
            started_at: current_process_started_at_text(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            backend: backend.to_string(),
            log_path: paths.log_file.to_string_lossy().to_string(),
        })
    }

    /// 为测试环境生成稳定的运行时元数据。
    ///
    /// # 参数
    /// - `backend`：后端名称
    ///
    /// # 返回值
    /// - `Self`：测试元数据
    pub fn for_test(backend: &str) -> Self {
        Self {
            instance_id: "test-instance-1".to_string(),
            pid: std::process::id(),
            started_at: current_process_started_at_text(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            backend: backend.to_string(),
            log_path: "C:/Temp/melo-tests/daemon.log".to_string(),
        }
    }

    /// 为测试环境生成带指定实例 ID 的运行时元数据。
    ///
    /// # 参数
    /// - `instance_id`：测试实例 ID
    /// - `backend`：后端名称
    ///
    /// # 返回值
    /// - `Self`：测试元数据
    #[cfg(test)]
    pub fn for_test_with_instance_id(instance_id: &str, backend: &str) -> Self {
        Self {
            instance_id: instance_id.to_string(),
            pid: std::process::id(),
            started_at: current_process_started_at_text(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            backend: backend.to_string(),
            log_path: "C:/Temp/melo-tests/daemon.log".to_string(),
        }
    }
}

/// 读取当前进程的真实启动时间文本，保证 pid + started_at 校验命中同一进程。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `String`：当前进程启动时间的 RFC3339 文本
fn current_process_started_at_text() -> String {
    let Ok(system) = System::new_all() else {
        return "1970-01-01T00:00:00Z".to_string();
    };
    let pid = Pid::from_u32(std::process::id());
    system
        .process(pid)
        .and_then(|process| {
            crate::daemon::registry::started_at_text_from_unix_seconds(process.start_time()).ok()
        })
        .unwrap_or_else(|| "1970-01-01T00:00:00Z".to_string())
}

/// 测试态 metadata reader，允许 integration tests 使用伪造音频文件跑通扫描链路。
struct FixtureMetadataReader;

impl crate::domain::library::metadata::MetadataReader for FixtureMetadataReader {
    /// 为测试文件构造稳定的元数据。
    ///
    /// # 参数
    /// - `path`：音频文件路径
    ///
    /// # 返回值
    /// - `MeloResult<crate::domain::library::metadata::SongMetadata>`：伪造的歌曲元数据
    fn read(
        &self,
        path: &std::path::Path,
    ) -> MeloResult<crate::domain::library::metadata::SongMetadata> {
        Ok(crate::domain::library::metadata::SongMetadata {
            title: path
                .file_stem()
                .and_then(|name| name.to_str())
                .unwrap_or("unknown")
                .to_string(),
            artist: Some("Fixture Artist".to_string()),
            album: Some("Fixture Album".to_string()),
            album_artist: None,
            year: None,
            track_no: None,
            disc_no: None,
            duration_seconds: Some(180.0),
            genre: None,
            lyrics: None,
            lyrics_source_kind: crate::domain::library::metadata::LyricsSourceKind::None,
            lyrics_format: None,
            embedded_artwork: None,
            format: path
                .extension()
                .and_then(|ext| ext.to_str())
                .map(|ext| ext.to_string()),
            bitrate: None,
            sample_rate: None,
            bit_depth: None,
            channels: None,
            acoustid_id: None,
            acoustid_fingerprint: None,
            ..Default::default()
        })
    }
}

/// daemon 共享应用状态。
#[derive(Clone)]
pub struct AppState {
    pub(crate) auth_sessions: Arc<crate::daemon::auth::AuthSessions>,
    /// 播放服务。
    pub player: Arc<PlayerService>,
    /// 可选纯 Rust 原生音频引擎引用（用于设备切换、独占模式与电平/频谱抽头）。
    pub audio_engine: Option<Arc<crate::domain::player::audio_engine::AudioEngineBackend>>,
    /// 多客户端 local 播放会话（内存）。
    pub client_sessions: Arc<crate::domain::player::client_session::ClientSessionRegistry>,
    /// 服务器出声控制权租约。
    pub output_lock: Arc<crate::domain::player::output_lock::OutputLockRegistry>,
    /// 全局配置。
    pub settings: Settings,
    /// 媒体库服务。
    pub library: LibraryService,
    /// 后台增量曲库扫描调度器。
    pub scan_manager: crate::domain::library::scanner::LibraryScanManager,
    /// 后台按需声学指纹计算调度器。
    pub fingerprint_manager: crate::domain::library::fingerprint::FingerprintManager,
    /// 后台离线听歌识曲 Landmark 星座图索引与查询调度器。
    pub landmark_manager: crate::domain::library::landmark::LandmarkIndexManager,
    /// 本机实时听歌识曲（麦克风 / Loopback）会话调度器。
    pub live_recognize_manager: crate::domain::library::audio_capture::LiveRecognizeManager,
    /// 流媒体按需转码与 LRU 磁盘缓存调度器。
    pub transcoder: crate::domain::library::transcode::StreamTranscoder,
    /// 歌单服务。
    pub playlists: PlaylistService,
    /// 听歌统计与多设备管理服务。
    pub stats: crate::domain::stats::ListeningStatsService,
    /// 基于 OpenDAL 的统一非音轨真源 Blob 存储服务。
    pub blobs: crate::domain::storage::BlobStore,
    /// 自定义歌词字体与通用跨端用户偏好仓储。
    pub fonts: crate::domain::fonts::FontRepository,
    /// 直接打开服务。
    pub open: Arc<crate::domain::open::service::OpenService>,
    /// 库/歌单领域事件总线。
    pub events: EventBus,
    /// rquickjs 沙盒插件注册表（启动时加载，单插件失败隔离）。
    pub plugins: Arc<PluginRegistry>,
    /// 统一后台任务队列与定时调度中心（独立 SQLite `jobloom.db`）。
    pub jobloom: jobloom::JobLoom,
    /// 独立 `jobloom.db` 文件路径（用于优雅停机 WAL checkpoint；纯内存单测为 `None`）。
    pub jobloom_db_path: Option<std::path::PathBuf>,
    /// 当前活动运行时任务存储。
    runtime_tasks: Arc<crate::daemon::tasks::RuntimeTaskStore>,
    /// 当前播放来源存储。
    playback_context: Arc<crate::daemon::playback_context::PlayingPlaylistStore>,
    /// daemon 运行时元数据。
    runtime: Arc<DaemonRuntimeMeta>,
    /// 可选的播放会话持久化仓储。
    session_store: Option<Arc<PlayerSessionStore>>,
    /// daemon 关闭通知器。
    shutdown_tx: watch::Sender<bool>,
    session_task: Arc<tokio::sync::Mutex<Option<tokio::task::JoinHandle<()>>>>,
    /// 进程单调启动时刻（用于 `/api/health` 运行时长计算）。
    started_instant: Arc<std::time::Instant>,
}

impl AppState {
    /// 使用生产播放后端构造应用状态。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<Self>`：生产用应用状态
    pub async fn new() -> MeloResult<Self> {
        Self::from_settings(Settings::load()?).await
    }

    /// 使用与监听地址鉴权检查相同的设置快照启动服务。
    pub async fn from_settings(settings: Settings) -> MeloResult<Self> {
        crate::core::db::bootstrap::DatabaseBootstrap::new(&settings)
            .prepare_runtime_database()
            .await?;
        let built = factory::build_backend(&settings)?;
        let backend_name = built.backend.backend_name().to_string();
        let runtime = DaemonRuntimeMeta::live(&backend_name)?;
        let mut state = Self::with_backend_and_runtime(
            built.backend,
            settings.clone(),
            runtime,
            built.notice,
            LibraryService::with_lofty,
        );
        state.audio_engine = built.audio_engine;
        let db = crate::core::db::connection::connect(&settings).await?;
        state.auth_sessions = Arc::new(
            crate::daemon::auth::AuthSessions::load_persistent(db.clone(), &settings.auth).await?,
        );
        let session_store = Arc::new(PlayerSessionStore::new(db));
        state
            .install_session_store(session_store, settings.player.restore_last_session)
            .await?;
        // 启动时将 config.toml 中可选声明的 [[library.roots]] 幂等合并同步进 SQLite library_roots 表。
        if !settings.library.roots.is_empty()
            && let Err(err) = state
                .library
                .repository()
                .sync_config_library_roots(&settings.library.roots)
                .await
        {
            tracing::warn!(
                target: "melo::daemon",
                error = %err,
                "failed to sync config library.roots on startup"
            );
        }
        let (jobloom, jobloom_db_path) =
            crate::daemon::job_center::open_sqlite_jobloom(settings.database.path.as_std_path())
                .await?;
        state.jobloom = jobloom;
        state.jobloom_db_path = Some(jobloom_db_path);
        let effective_interval = state
            .library
            .repository()
            .get_server_runtime_config()
            .await
            .map(|c| c.scan_interval_minutes)
            .unwrap_or(settings.library.scan_interval_minutes);
        state.sync_library_scan_schedule(effective_interval).await?;
        crate::daemon::auto_scrape::register_auto_scrape_job(&state)?;
        crate::daemon::auto_scrape::register_auto_scrape_schedule(&state).await?;
        crate::domain::download::register_media_download_job(&state)?;
        Ok(state)
    }

    /// 使用指定后端构造应用状态。
    ///
    /// # 参数
    /// - `backend`：播放后端
    ///
    /// # 返回值
    /// - `Self`：应用状态
    pub fn with_backend(backend: Arc<dyn PlaybackBackend>) -> Self {
        let backend_name = backend.backend_name().to_string();
        Self::with_backend_and_runtime(
            backend,
            Settings::default(),
            DaemonRuntimeMeta::for_test(&backend_name),
            None,
            LibraryService::for_test,
        )
    }

    /// 使用指定后端与配置构造应用状态。
    ///
    /// # 参数
    /// - `backend`：播放后端
    /// - `settings`：全局配置
    /// - `runtime`：daemon 运行时元数据
    /// - `library_factory`：媒体库服务工厂
    ///
    /// # 返回值
    /// - `Self`：应用状态
    fn with_backend_and_runtime<F>(
        backend: Arc<dyn PlaybackBackend>,
        settings: Settings,
        runtime: DaemonRuntimeMeta,
        backend_notice: Option<String>,
        library_factory: F,
    ) -> Self
    where
        F: FnOnce(Settings) -> LibraryService,
    {
        let player = Arc::new(PlayerService::new_with_notice(backend, backend_notice));
        player.install_play_history(Arc::new(
            crate::domain::library::play_history::PlayHistoryRepository::new(settings.clone()),
        ));
        player.start_runtime_event_loop();
        player.start_progress_loop();
        let events = EventBus::new();
        // daemon 启动时加载 rquickjs 沙盒插件；单插件失败不影响进程。
        let plugins = Arc::new(PluginRegistry::load_from_settings(&settings));
        let transcoder =
            crate::domain::library::transcode::StreamTranscoder::from_settings(&settings);
        let library = library_factory(settings.clone()).with_events(events.clone());
        let playlists = PlaylistService::new(settings.clone()).with_events(events.clone());
        let stats = crate::domain::stats::ListeningStatsService::new(settings.clone());
        let blobs = crate::domain::storage::BlobStore::from_settings(&settings);
        let fonts = crate::domain::fonts::FontRepository::new(settings.clone(), blobs.clone());
        let runtime_tasks = Arc::new(crate::daemon::tasks::RuntimeTaskStore::new());
        let playback_context =
            Arc::new(crate::daemon::playback_context::PlayingPlaylistStore::default());
        let open = Arc::new(crate::domain::open::service::OpenService::new(
            settings.clone(),
            library.clone(),
            playlists.clone(),
            Arc::clone(&player),
            Arc::clone(&runtime_tasks),
            Arc::clone(&playback_context),
        ));
        Self {
            player,
            auth_sessions: Arc::default(),
            audio_engine: None,
            client_sessions: Arc::new(
                crate::domain::player::client_session::ClientSessionRegistry::new(),
            ),
            output_lock: Arc::new(crate::domain::player::output_lock::OutputLockRegistry::new()),
            settings,
            library: library.clone(),
            scan_manager: library.scanner().clone(),
            fingerprint_manager: crate::domain::library::fingerprint::FingerprintManager::new(),
            landmark_manager: crate::domain::library::landmark::LandmarkIndexManager::new(),
            live_recognize_manager:
                crate::domain::library::audio_capture::LiveRecognizeManager::new(),
            transcoder,
            playlists,
            stats,
            blobs,
            fonts,
            open,
            events,
            plugins,
            jobloom: crate::daemon::job_center::memory_jobloom(),
            jobloom_db_path: None,
            runtime_tasks,
            playback_context,
            runtime: Arc::new(runtime),
            session_store: None,
            shutdown_tx: watch::channel(false).0,
            session_task: Arc::default(),
            started_instant: Arc::new(std::time::Instant::now()),
        }
    }

    /// 使用指定后端与会话仓储构造应用状态，并按配置决定是否恢复会话。
    ///
    /// # 参数
    /// - `backend`：播放后端
    /// - `session_store`：播放器会话仓储
    /// - `settings`：全局配置（使用其中的 `restore_last_session`）
    ///
    /// # 返回值
    /// - `MeloResult<Self>`：应用状态
    pub async fn with_backend_and_session_store(
        backend: Arc<dyn PlaybackBackend>,
        session_store: Arc<PlayerSessionStore>,
        settings: Settings,
    ) -> MeloResult<Self> {
        let backend_name = backend.backend_name().to_string();
        let mut state = Self::with_backend_and_runtime(
            backend,
            settings.clone(),
            DaemonRuntimeMeta::for_test(&backend_name),
            None,
            LibraryService::for_test,
        );
        state
            .install_session_store(session_store, settings.player.restore_last_session)
            .await?;
        Ok(state)
    }

    /// 安装会话仓储：按需恢复并启动自动保存循环。
    ///
    /// # 参数
    /// - `session_store`：播放器会话仓储
    /// - `restore`：是否在启动时恢复上次会话
    ///
    /// # 返回值
    /// - `MeloResult<()>`：安装结果
    async fn install_session_store(
        &mut self,
        session_store: Arc<PlayerSessionStore>,
        restore: bool,
    ) -> MeloResult<()> {
        if restore && let Some(persisted) = session_store.load().await? {
            let _ = self.player.restore_persisted_session(persisted).await?;
        }
        self.session_store = Some(Arc::clone(&session_store));
        *self.session_task.lock().await = Some(self.spawn_session_save_loop(session_store));
        Ok(())
    }

    /// 构造测试用应用状态。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Self`：测试用状态
    pub async fn for_test() -> Self {
        let settings = Settings::for_test(
            std::env::temp_dir()
                .join("melo-tests")
                .join(format!("app-state-{}.db", Uuid::new_v4())),
        );
        Self::for_test_with_settings(settings).await
    }

    /// 构造带指定配置的测试用应用状态。
    ///
    /// # 参数
    /// - `settings`：测试配置
    ///
    /// # 返回值
    /// - `Self`：测试用状态
    pub async fn for_test_with_settings(mut settings: Settings) -> Self {
        // 避免 Settings::default() 指向真实用户库：测试并发迁移会互相踩。
        let default_db = crate::core::config::paths::default_database_path();
        if settings.database.path.as_std_path() == default_db.as_path() {
            settings.database.path = camino::Utf8PathBuf::from_path_buf(
                std::env::temp_dir()
                    .join("melo-tests")
                    .join(format!("app-state-{}.db", Uuid::new_v4())),
            )
            .expect("测试数据库路径必须是 UTF-8");
        }

        crate::core::db::bootstrap::DatabaseBootstrap::new(&settings)
            .init()
            .await
            .expect("测试态 AppState 初始化数据库失败");
        let db = crate::core::db::connection::connect(&settings)
            .await
            .expect("测试态 AppState 连接数据库失败");
        let auth_sessions = Arc::new(
            crate::daemon::auth::AuthSessions::load_persistent(db, &settings.auth)
                .await
                .expect("测试态 AppState 恢复持久化会话失败"),
        );
        let backend = Arc::new(NoopBackend);
        let mut state = Self::with_backend_and_runtime(
            backend,
            settings,
            DaemonRuntimeMeta::for_test("noop"),
            None,
            |settings| LibraryService::new(settings, Arc::new(FixtureMetadataReader)),
        );
        let (jobloom, jobloom_db_path) = crate::daemon::job_center::open_sqlite_jobloom(
            state.settings.database.path.as_std_path(),
        )
        .await
        .expect("测试态 AppState 初始化 JobLoom SQLite 失败");
        state.auth_sessions = auth_sessions;
        state.jobloom = jobloom;
        state.jobloom_db_path = Some(jobloom_db_path);
        let effective_interval = state
            .library
            .repository()
            .get_server_runtime_config()
            .await
            .map(|c| c.scan_interval_minutes)
            .unwrap_or(state.settings.library.scan_interval_minutes);
        state
            .sync_library_scan_schedule(effective_interval)
            .await
            .expect("测试态 AppState 注册 library_scan 调度失败");
        crate::daemon::auto_scrape::register_auto_scrape_job(&state)
            .expect("测试态 AppState 注册 auto_scrape_song 任务失败");
        crate::daemon::auto_scrape::register_auto_scrape_schedule(&state)
            .await
            .expect("测试态 AppState 注册 auto_scrape_enqueue 调度失败");
        crate::domain::download::register_media_download_job(&state)
            .expect("测试态 AppState 注册 media_download_item 任务失败");
        state
    }

    /// 构造带指定实例 ID 的测试用应用状态。
    ///
    /// # 参数
    /// - `instance_id`：测试实例 ID
    ///
    /// # 返回值
    /// - `Self`：测试用状态
    #[cfg(test)]
    pub(crate) fn for_test_with_instance_id(instance_id: &str) -> Self {
        let backend = Arc::new(NoopBackend);
        Self::with_backend_and_runtime(
            backend,
            Settings::default(),
            DaemonRuntimeMeta::for_test_with_instance_id(instance_id, "noop"),
            None,
            LibraryService::for_test,
        )
    }

    /// 启动播放器会话保存循环。
    ///
    /// # 参数
    /// - `session_store`：播放器会话仓储
    ///
    /// # 返回值
    /// - 关闭时需要等待的保存任务。
    fn spawn_session_save_loop(
        &self,
        session_store: Arc<PlayerSessionStore>,
    ) -> tokio::task::JoinHandle<()> {
        let player = Arc::clone(&self.player);
        let mut shutdown = self.shutdown_tx.subscribe();
        let mut receiver = player.subscribe();
        tokio::spawn(async move {
            let mut last_saved = None;
            loop {
                tokio::select! {
                    biased;
                    _=shutdown.changed()=>break,
                    changed=receiver.changed()=>{
                        if changed.is_err(){break;}
                        let current=player.export_persisted_session().await;
                        if session_store.should_persist(last_saved.as_ref(), &current) {
                            match session_store.save(&current).await {
                                Ok(())=>last_saved=Some(current),
                                Err(err)=>tracing::warn!(error=%err,"player_session_save_failed"),
                            }
                        }
                    }
                }
            }
        })
    }

    /// 接入停止且 HTTP 请求排空后，收拢写入者，再进行唯一一次终态保存。
    pub async fn drain_background_tasks(&self) {
        self.request_shutdown();
        self.open.shutdown().await;
        self.scan_manager
            .cancel_and_wait(std::time::Duration::from_secs(5))
            .await;
        self.fingerprint_manager
            .cancel_and_wait(std::time::Duration::from_secs(5))
            .await;
        self.landmark_manager.cancel();
        self.live_recognize_manager.stop();
        self.player.shutdown().await;
        if let Some(task) = self.session_task.lock().await.take()
            && let Err(err) = task.await
        {
            tracing::warn!(error=%err,"player_session_task_failed");
        }
        self.flush_persisted_session().await;
    }

    /// 在关闭路径强制刷新一次会话快照。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - 无
    pub async fn flush_persisted_session(&self) {
        let Some(session_store) = self.session_store.as_ref() else {
            return;
        };
        let current = self.player.export_persisted_session().await;
        if let Err(err) = session_store.save(&current).await {
            tracing::warn!(
                target: "melo::player::session",
                error = %err,
                "failed to flush player session on shutdown"
            );
        }
    }

    /// 通过共享的直接打开服务处理一个打开请求。
    ///
    /// # 参数
    /// - `request`：直接打开请求
    ///
    /// # 返回值
    /// - `crate::core::error::MeloResult<crate::domain::open::service::OpenResponse>`：打开结果
    pub async fn open_target(
        &self,
        request: crate::domain::open::service::OpenRequest,
    ) -> crate::core::error::MeloResult<crate::domain::open::service::OpenResponse> {
        self.open.open(request).await
    }

    /// 按当前运行态间隔热同步 JobLoom `library_scan` 定时任务定义与暂停状态。
    ///
    /// # 参数
    /// - `interval_minutes`：定时扫描间隔（分钟，`0` 表示暂停自动定时触发）
    ///
    /// # 返回值
    /// - `MeloResult<()>`：同步结果
    pub async fn sync_library_scan_schedule(&self, interval_minutes: u64) -> MeloResult<()> {
        crate::daemon::job_center::sync_library_scan_schedule(self, interval_minutes).await
    }

    /// 返回共享的运行时任务存储。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Arc<crate::daemon::tasks::RuntimeTaskStore>`：运行时任务存储
    pub fn runtime_tasks(&self) -> Arc<crate::daemon::tasks::RuntimeTaskStore> {
        Arc::clone(&self.runtime_tasks)
    }

    /// 设置当前播放来源。
    ///
    /// # 参数
    /// - `name`：歌单名
    /// - `kind`：歌单类型
    ///
    /// # 返回值
    /// - 无
    pub fn set_current_playlist_context(&self, name: &str, kind: &str) {
        self.playback_context
            .set(crate::daemon::playback_context::PlayingPlaylistContext {
                name: name.to_string(),
                kind: kind.to_string(),
            });
    }

    /// 清空当前播放来源。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - 无
    pub fn clear_current_playlist_context(&self) {
        self.playback_context.clear();
    }

    /// 读取当前播放来源。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Option<crate::daemon::playback_context::PlayingPlaylistContext>`：当前播放来源
    pub fn current_playlist_context(
        &self,
    ) -> Option<crate::daemon::playback_context::PlayingPlaylistContext> {
        self.playback_context.current()
    }

    /// 返回当前轻量播放运行时快照。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `crate::core::model::playback_runtime::PlaybackRuntimeSnapshot`：当前轻量播放运行时快照
    pub async fn playback_runtime_snapshot(
        &self,
    ) -> crate::core::model::playback_runtime::PlaybackRuntimeSnapshot {
        self.player
            .runtime_snapshot(self.current_playlist_context().map(|context| context.name))
            .await
    }

    /// 返回新客户端初始化所需的 bootstrap 快照。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<ClientBootstrapSnapshot>`：bootstrap 快照
    pub async fn client_bootstrap(&self) -> MeloResult<ClientBootstrapSnapshot> {
        Ok(ClientBootstrapSnapshot {
            runtime: self.playback_runtime_snapshot().await,
            default_playback_mode: self.settings.player.default_mode,
            current_source_ref: self.current_playlist_context().map(|context| context.name),
        })
    }

    /// 轻量提交一个歌单播放命令，并返回确认目标所需的最小信息。
    ///
    /// # 参数
    /// - `name`：歌单名
    /// - `start_index`：起播索引
    ///
    /// # 返回值
    /// - `MeloResult<crate::api::playlist::PlaylistPlayCommandResponse>`：轻量播放命令结果
    pub async fn submit_playlist_play_command(
        &self,
        name: &str,
        start_index: usize,
    ) -> MeloResult<crate::api::playlist::PlaylistPlayCommandResponse> {
        let preview = self.playlists.preview(name).await?;
        let target = preview.get(start_index).ok_or_else(|| {
            crate::core::error::MeloError::Message("queue index out of range".to_string())
        })?;
        let items = self.playlists.queue_items(name).await?;
        let source_kind = self
            .playlists
            .list_all()
            .await?
            .into_iter()
            .find(|playlist| playlist.name == name)
            .map(|playlist| playlist.kind)
            .unwrap_or_else(|| "static".to_string());

        let snapshot = self.player.replace_queue(items, start_index).await?;
        self.set_current_playlist_context(name, &source_kind);

        Ok(crate::api::playlist::PlaylistPlayCommandResponse {
            source_name: name.to_string(),
            source_kind,
            target_song_id: target.id,
            target_index: start_index,
            accepted_generation: snapshot.version,
        })
    }

    /// 返回兼容旧版 TUI 的聚合快照。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<crate::core::model::tui::TuiSnapshot>`：旧版 TUI 聚合快照
    pub async fn legacy_tui_snapshot(&self) -> MeloResult<crate::core::model::tui::TuiSnapshot> {
        self.tui_snapshot().await
    }

    /// 聚合当前播放器状态和活动运行时任务，供 TUI 等前端一次性消费。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<crate::core::model::tui::TuiSnapshot>`：当前 TUI 聚合快照
    pub async fn tui_snapshot(&self) -> MeloResult<crate::core::model::tui::TuiSnapshot> {
        let player = self.player.snapshot().await;
        let current = self.playback_context.current();
        let current_track = if let Some(song) = player.current_song.as_ref() {
            let song_id = song.song_id;
            let song_record = self.playlists.song_record(song_id).await?;
            let artwork = self.playlists.artwork_for_song(song_id).await?;
            crate::core::model::tui::CurrentTrackSnapshot {
                song_id: Some(song_id),
                title: Some(song.title.clone()),
                lyrics: song_record.as_ref().and_then(|song| song.lyrics.clone()),
                lyrics_source_kind: song_record
                    .as_ref()
                    .map(|song| song.lyrics_source_kind.clone()),
                artwork: artwork.map(|artwork| crate::core::model::tui::ArtworkRefSnapshot {
                    source_kind: artwork.source_kind,
                    source_path: artwork.source_path,
                }),
            }
        } else {
            crate::core::model::tui::CurrentTrackSnapshot::default()
        };
        let mut visible_playlists = self
            .playlists
            .list_all()
            .await?
            .into_iter()
            .map(|playlist| crate::core::model::tui::PlaylistListItem {
                is_current_playing_source: current
                    .as_ref()
                    .is_some_and(|context| context.name == playlist.name),
                is_ephemeral: playlist.kind == "ephemeral",
                name: playlist.name,
                kind: playlist.kind,
                count: playlist.count,
            })
            .collect::<Vec<_>>();
        let current_playing_playlist =
            current.map(|context| crate::core::model::tui::PlaylistListItem {
                name: context.name.clone(),
                kind: context.kind.clone(),
                count: player.queue_len,
                is_current_playing_source: true,
                is_ephemeral: context.kind == "ephemeral",
            });

        visible_playlists.sort_by(|left, right| left.name.cmp(&right.name));

        Ok(crate::core::model::tui::TuiSnapshot {
            player,
            active_task: self.runtime_tasks.current(),
            playlist_browser: crate::core::model::tui::PlaylistBrowserSnapshot {
                default_view: crate::core::model::tui::TuiViewKind::Playlist,
                default_selected_playlist: current_playing_playlist
                    .as_ref()
                    .map(|playlist| playlist.name.clone()),
                current_playing_playlist,
                visible_playlists,
            },
            current_track,
        })
    }

    /// 返回当前 daemon 的系统状态响应。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `crate::api::system::DaemonStatusResponse`：当前系统状态
    pub fn system_status(&self) -> crate::api::system::DaemonStatusResponse {
        crate::api::system::DaemonStatusResponse {
            instance_id: self.runtime.instance_id.clone(),
            pid: self.runtime.pid,
            started_at: self.runtime.started_at.clone(),
            version: self.runtime.version.clone(),
            backend: self.runtime.backend.clone(),
            log_path: self.runtime.log_path.clone(),
            shutdown_requested: self.shutdown_requested(),
        }
    }

    /// 为当前监听地址生成完整注册信息。
    ///
    /// # 参数
    /// - `listener_addr`：实际监听地址
    ///
    /// # 返回值
    /// - `crate::daemon::registry::DaemonRegistration`：当前 daemon 注册信息
    pub fn daemon_registration(
        &self,
        listener_addr: SocketAddr,
    ) -> crate::daemon::registry::DaemonRegistration {
        let base_url = if listener_addr.ip().is_unspecified() {
            if listener_addr.is_ipv6() {
                format!("http://[::1]:{}", listener_addr.port())
            } else {
                format!("http://127.0.0.1:{}", listener_addr.port())
            }
        } else {
            format!("http://{listener_addr}")
        };
        let api_token = if self.settings.auth.enabled {
            let trimmed = self.settings.auth.token.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        } else {
            None
        };
        let data_dir = Some(
            crate::domain::tools::derive_data_dir(&self.settings)
                .to_string_lossy()
                .into_owned(),
        );
        crate::daemon::registry::DaemonRegistration {
            instance_id: self.runtime.instance_id.clone(),
            base_url,
            pid: self.runtime.pid,
            started_at: self.runtime.started_at.clone(),
            version: self.runtime.version.clone(),
            backend: self.runtime.backend.clone(),
            host: listener_addr.ip().to_string(),
            port: listener_addr.port(),
            log_path: self.runtime.log_path.clone(),
            data_dir,
            api_token,
        }
    }

    /// 返回当前 docs 可见性模式。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `crate::core::config::settings::DaemonDocsMode`：docs 模式
    pub fn docs_mode(&self) -> crate::core::config::settings::DaemonDocsMode {
        self.settings.daemon.docs
    }

    /// 请求 daemon 进入关闭流程。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - 无
    pub fn request_shutdown(&self) {
        self.shutdown_tx.send_replace(true);
        self.scan_manager.cancel();
    }

    /// 订阅 daemon 关闭通知（不持有 `AppState` 强引用，避免后台任务阻止状态释放）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `watch::Receiver<bool>`：收到 `true` 或发送端关闭时表示 daemon 正在退出
    pub fn subscribe_shutdown(&self) -> watch::Receiver<bool> {
        self.shutdown_tx.subscribe()
    }

    /// 等待 daemon 收到关闭信号。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - 无
    pub async fn wait_for_shutdown(&self) {
        let mut rx = self.shutdown_tx.subscribe();
        let _ = rx.wait_for(|value| *value).await;
    }

    /// 判断当前是否已收到关闭请求。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `bool`：是否已请求关闭
    pub fn shutdown_requested(&self) -> bool {
        *self.shutdown_tx.borrow()
    }

    /// 返回 daemon 自启动以来已运行的秒数。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `u64`：运行时长（秒）
    pub fn uptime_seconds(&self) -> u64 {
        self.started_instant.elapsed().as_secs()
    }

    /// 返回共享运行时任务存储（供后台扫描同步汇报）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Arc<crate::daemon::tasks::RuntimeTaskStore>`：运行时任务存储
    pub fn runtime_tasks_store(&self) -> Arc<crate::daemon::tasks::RuntimeTaskStore> {
        Arc::clone(&self.runtime_tasks)
    }
}

/// 构造测试用 router。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `Router`：测试路由
pub async fn test_router() -> axum::Router {
    let state = AppState::for_test().await;
    crate::daemon::server::router(state)
}

/// 构造带指定配置的测试用 router。
///
/// # 参数
/// - `settings`：测试配置
///
/// # 返回值
/// - `Router`：测试路由
pub async fn test_router_with_settings(settings: Settings) -> axum::Router {
    let state = AppState::for_test_with_settings(settings).await;
    crate::daemon::server::router(state)
}

#[cfg(test)]
mod tests;
