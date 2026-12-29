use std::path::PathBuf;
use std::sync::Arc;

use futures_util::stream::{self, StreamExt};

use crate::core::config::settings::Settings;
use crate::core::error::MeloResult;
use crate::daemon::tasks::RuntimeTaskHandle;
use crate::domain::library::service::LibraryService;
use crate::domain::player::service::PlayerService;
use crate::domain::playlist::service::PlaylistService;

/// 目录直开后台补扫协调器。
///
/// 它负责并发读取剩余文件，但始终按发现顺序提交到歌单和播放队列里，
/// 这样前台可以更快进入 TUI，同时又不会打乱用户看到的曲目顺序。
#[derive(Clone)]
pub(crate) struct BackgroundScanCoordinator {
    settings: Settings,
    library: LibraryService,
    playlists: PlaylistService,
    player: Arc<PlayerService>,
}

/// 后台补扫任务所需的静态上下文。
pub(crate) struct BackgroundScanRequest {
    pub(crate) playlist_id: i64,
    pub(crate) generation: u64,
    pub(crate) initial_count: usize,
    pub(crate) remaining_paths: Vec<PathBuf>,
}

impl BackgroundScanCoordinator {
    /// 创建新的后台补扫协调器。
    ///
    /// # 参数
    /// - `settings`：全局配置
    /// - `library`：媒体库服务
    /// - `playlists`：歌单服务
    /// - `player`：播放器服务
    ///
    /// # 返回值
    /// - `Self`：后台补扫协调器
    pub(crate) fn new(
        settings: Settings,
        library: LibraryService,
        playlists: PlaylistService,
        player: Arc<PlayerService>,
    ) -> Self {
        Self {
            settings,
            library,
            playlists,
            player,
        }
    }

    /// 启动后台补扫任务。
    ///
    /// # 参数
    /// - `task`：运行时任务句柄
    /// - `request`：后台补扫任务的静态上下文
    ///
    /// # 返回值
    /// - 无
    pub(crate) fn spawn(
        &self,
        task: RuntimeTaskHandle,
        request: BackgroundScanRequest,
    ) -> tokio::task::JoinHandle<()> {
        let this = self.clone();
        tokio::spawn(async move {
            if let Err(err) = this.run(task.clone(), request).await {
                task.mark_failed(err.to_string());
            }
        })
    }

    /// 执行后台补扫主流程。
    ///
    /// # 参数
    /// - `task`：运行时任务句柄
    /// - `request`：后台补扫任务的静态上下文
    ///
    /// # 返回值
    /// - `MeloResult<()>`：执行结果
    async fn run(&self, task: RuntimeTaskHandle, request: BackgroundScanRequest) -> MeloResult<()> {
        let BackgroundScanRequest {
            playlist_id,
            generation,
            initial_count,
            remaining_paths,
        } = request;
        let mut indexed = initial_count;
        // 按批次并发读取、按发现顺序提交，避免每新增一首就改写完整歌单。
        let mut batches = stream::iter(remaining_paths)
            .map(|path| async move { self.library.ensure_song_id_for_path(&path).await })
            .buffered(self.settings.open.background_jobs.clamp(1, 16))
            .chunks(64);
        while let Some(batch) = batches.next().await {
            let ids = batch.into_iter().collect::<MeloResult<Vec<_>>>()?;
            let items = self.library.queue_items_for_song_ids(&ids).await?;
            let name = items.last().map(|item| item.title.clone());
            if !self.player.append_if_generation(generation, items).await? {
                task.mark_failed("open_superseded".into());
                return Ok(());
            }
            self.playlists.append_ephemeral(playlist_id, &ids).await?;
            indexed += ids.len();
            task.mark_indexing(indexed, indexed, name);
        }
        task.mark_completed(indexed);
        Ok(())
    }
}
