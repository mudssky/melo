use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::stream::{self, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::core::db::connection::connect;
use crate::core::error::{MeloError, MeloResult};
use crate::daemon::tasks::RuntimeTaskStore;
use crate::domain::events::LibraryEvent;
use crate::domain::library::metadata::{LyricsSourceKind, MetadataReader};
use crate::domain::library::repository::{FileStats, LibraryRepository, RootScanStatsUpdate};
use crate::domain::library::service::LibraryService;

#[cfg(test)]
mod tests;

/// 单次扫描在内存中保留的最多失败明细条数，避免异常目录撑爆响应体积。
const MAX_RECORDED_SCAN_ERRORS: usize = 100;

/// 扫描模式。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ScanMode {
    /// 增量扫描：按音频与附属资源复合指纹跳过未变更文件。
    #[default]
    Incremental,
    /// 全量重扫：忽略文件指纹缓存，强制重新解析所有音频元数据与封面/歌词。
    Full,
}

/// 扫描任务运行状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ScanJobStatus {
    /// 后台扫描进行中。
    Running,
    /// 扫描已完成（可能含单曲非致命错误或掉盘告警）。
    Completed,
    /// 扫描被用户或停机信号主动取消。
    Cancelled,
    /// 扫描任务发生不可恢复错误而中止。
    Failed,
}

/// 单曲扫描失败记录。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct ScanErrorItem {
    /// 失败音频文件路径。
    pub path: String,
    /// 错误原因描述。
    pub error: String,
}

/// 后台扫描任务进度与结果快照。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct ScanProgressSnapshot {
    /// 扫描任务 ID。
    pub job_id: String,
    /// 当前状态。
    pub status: ScanJobStatus,
    /// 扫描模式（增量 / 全量）。
    pub mode: ScanMode,
    /// 本次扫描覆盖的根目录列表。
    pub roots: Vec<String>,
    /// 已发现的音频文件总数。
    pub discovered_count: usize,
    /// 已处理的音频文件数（新增 + 更新 + 跳过 + 失败）。
    pub processed_count: usize,
    /// 本次新增入库数。
    pub added_count: usize,
    /// 本次检测到变更并更新的歌曲数。
    pub updated_count: usize,
    /// 本次增量指纹命中跳过数。
    pub skipped_count: usize,
    /// 本次清理的磁盘已缺失歌曲索引数。
    pub pruned_count: usize,
    /// 单曲读取或写入失败总数。
    pub error_count: usize,
    /// 当前正在处理的文件或根目录路径。
    pub current_path: Option<String>,
    /// 非致命告警（例如根目录临时不可用/疑似掉盘触发的防误删保护提示）。
    pub warnings: Vec<String>,
    /// 单曲失败样本（最多保留 100 条）。
    pub errors: Vec<ScanErrorItem>,
    /// 任务开始时间（RFC3339）。
    pub started_at: String,
    /// 任务结束时间（RFC3339，进行中为 `None`）。
    pub finished_at: Option<String>,
    /// 已耗时或总耗时（毫秒）。
    pub duration_ms: u64,
}

/// 扫描行为参数。
#[derive(Debug, Clone, Copy)]
pub struct ScanOptions {
    /// 增量或全量模式。
    pub mode: ScanMode,
    /// 扫描完成后是否清理该根目录下磁盘已消失的失效索引（受掉盘保护约束）。
    pub prune_missing: bool,
    /// 并行读取元数据的工作并发度。
    pub concurrency: usize,
}

impl ScanProgressSnapshot {
    /// 旧同步接口必须向调用方报告中断和错误，而不能返回局部结果冒充成功。
    pub(crate) fn ensure_success(&self) -> MeloResult<()> {
        if self.status == ScanJobStatus::Cancelled {
            return Err(MeloError::Message("scan_cancelled".into()));
        }
        if self.status != ScanJobStatus::Completed
            || self.error_count > 0
            || !self.warnings.is_empty()
        {
            return Err(MeloError::Message(
                self.warnings
                    .first()
                    .cloned()
                    .or_else(|| self.errors.first().map(|e| e.error.clone()))
                    .unwrap_or_else(|| "scan_failed".into()),
            ));
        }
        Ok(())
    }
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            mode: ScanMode::Incremental,
            prune_missing: true,
            concurrency: 4,
        }
    }
}

/// 磁盘发现阶段产出的音频文件条目（复用 `WalkDir` 元数据，避免重复 stat）。
struct DiscoveredAudioFile {
    path: PathBuf,
    path_text: String,
    stats: FileStats,
}

/// 根目录预检与发现结果。
enum RootDiscovery {
    /// 根目录不可达（不存在或非目录）：跳过扫描并保护存量索引不被误删。
    Unavailable(String),
    /// 根目录存在但完全为空目录（无任何子项），用于触发掉盘保护判断。
    EmptyDirectory,
    /// 正常发现的音频文件列表。
    Files(Vec<DiscoveredAudioFile>),
}

/// 单曲元数据读取结果。
struct ReadTrackOutcome {
    path: PathBuf,
    is_new: bool,
    fingerprint: FileStats,
    result: MeloResult<(
        crate::domain::library::metadata::SongMetadata,
        Option<String>,
        Option<PathBuf>,
    )>,
}

/// 后台大曲库扫描调度器，负责防并发重入、进度快照、取消控制与优雅停机等待。
#[derive(Clone)]
pub struct LibraryScanManager {
    inner: Arc<Mutex<ScanManagerState>>,
}

struct ScanManagerState {
    running: bool,
    cancel_flag: Option<Arc<AtomicBool>>,
    latest: Option<ScanProgressSnapshot>,
    completion: Option<tokio::sync::watch::Receiver<bool>>,
}

impl Default for LibraryScanManager {
    fn default() -> Self {
        Self::new()
    }
}

impl LibraryScanManager {
    /// 创建扫描调度器。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Self`：空闲态扫描调度器
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(ScanManagerState {
                running: false,
                cancel_flag: None,
                latest: None,
                completion: None,
            })),
        }
    }

    /// 返回当前是否有扫描任务正在执行。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `bool`：正在扫描时返回 `true`
    pub fn is_running(&self) -> bool {
        self.inner.lock().unwrap_or_else(|p| p.into_inner()).running
    }

    /// 返回当前或最近一次扫描任务的快照。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Option<ScanProgressSnapshot>`：最近任务快照；从未扫描过时为 `None`
    pub fn snapshot(&self) -> Option<ScanProgressSnapshot> {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .latest
            .clone()
    }

    /// 请求取消当前正在进行的扫描任务。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `bool`：存在运行中任务并成功下发取消信号时返回 `true`
    pub fn cancel(&self) -> bool {
        let guard = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        if guard.running
            && let Some(flag) = &guard.cancel_flag
        {
            flag.store(true, Ordering::SeqCst);
            return true;
        }
        false
    }

    /// 在 daemon 优雅停机（`SIGTERM` / `SIGINT`）时取消活跃扫描并最多等待指定时长落盘退出。
    ///
    /// # 参数
    /// - `timeout`：最长等待时间
    ///
    /// # 返回值
    /// - 无
    pub async fn cancel_and_wait(&self, timeout: Duration) {
        let mut completion = {
            let guard = self.inner.lock().unwrap_or_else(|p| p.into_inner());
            let Some(flag) = &guard.cancel_flag else {
                return;
            };
            flag.store(true, Ordering::Release);
            guard.completion.clone()
        };
        if let Some(rx) = &mut completion {
            let _ = tokio::time::timeout(timeout, rx.changed()).await;
        }
    }

    /// 异步启动一个后台扫描任务并立即返回初始快照。
    ///
    /// 若已有扫描任务在运行则返回 `library_scan_already_running` 错误，防止并发扫库争抢 I/O。
    ///
    /// # 参数
    /// - `library`：媒体库服务
    /// - `runtime_tasks`：运行时任务存储（用于同步推送给旧任务观测端）
    /// - `roots`：待扫描目录列表
    /// - `options`：扫描选项
    ///
    /// # 返回值
    /// - `MeloResult<ScanProgressSnapshot>`：已启动任务的初始快照
    pub fn start_background_scan(
        &self,
        library: LibraryService,
        runtime_tasks: Option<Arc<RuntimeTaskStore>>,
        roots: Vec<PathBuf>,
        options: ScanOptions,
    ) -> MeloResult<ScanProgressSnapshot> {
        self.start(library, runtime_tasks, roots, options, None)
    }

    fn start(
        &self,
        library: LibraryService,
        runtime_tasks: Option<Arc<RuntimeTaskStore>>,
        roots: Vec<PathBuf>,
        options: ScanOptions,
        result_tx: Option<oneshot::Sender<ScanProgressSnapshot>>,
    ) -> MeloResult<ScanProgressSnapshot> {
        if roots.is_empty() {
            return Err(MeloError::Message("scan_roots_empty".to_string()));
        }

        let (done_tx, done_rx) = tokio::sync::watch::channel(false);
        let job_id = Uuid::new_v4().to_string();
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let root_labels: Vec<String> = roots
            .iter()
            .map(|p| LibraryRepository::normalize_root_path(&p.to_string_lossy()))
            .collect();
        let initial = ScanProgressSnapshot {
            job_id: job_id.clone(),
            status: ScanJobStatus::Running,
            mode: options.mode,
            roots: root_labels,
            discovered_count: 0,
            processed_count: 0,
            added_count: 0,
            updated_count: 0,
            skipped_count: 0,
            pruned_count: 0,
            error_count: 0,
            current_path: None,
            warnings: Vec::new(),
            errors: Vec::new(),
            started_at: crate::core::db::now_text(),
            finished_at: None,
            duration_ms: 0,
        };

        {
            let mut guard = self.inner.lock().unwrap_or_else(|p| p.into_inner());
            if guard.running {
                return Err(MeloError::Message(
                    "library_scan_already_running".to_string(),
                ));
            }
            guard.completion = Some(done_rx);
            guard.running = true;
            guard.cancel_flag = Some(Arc::clone(&cancel_flag));
            guard.latest = Some(initial.clone());
        }

        let manager = self.clone();
        tokio::spawn(async move {
            let started = Instant::now();
            let result = execute_scan_job(
                &manager,
                &library,
                runtime_tasks.as_deref(),
                &roots,
                options,
                &cancel_flag,
                started,
            )
            .await;

            if let Err(err) = result {
                manager.update_snapshot(|snap| {
                    snap.status = ScanJobStatus::Failed;
                    snap.current_path = None;
                    snap.finished_at = Some(crate::core::db::now_text());
                    snap.duration_ms = started.elapsed().as_millis() as u64;
                    snap.warnings.push(format!("scan_failed: {err}"));
                });
            }

            {
                let mut guard = manager.inner.lock().unwrap_or_else(|p| p.into_inner());
                guard.running = false;
                guard.cancel_flag = None;
                guard.completion = None;
                if let (Some(tx), Some(snap)) = (result_tx, guard.latest.as_ref()) {
                    let _ = tx.send(snap.clone());
                }
                done_tx.send_replace(true);
            }
        });

        Ok(initial)
    }

    /// 同步等待扫描任务执行完成（供测试与需要阻塞结果的调用方使用）。
    ///
    /// # 参数
    /// - `library`：媒体库服务
    /// - `runtime_tasks`：可选运行时任务存储
    /// - `roots`：待扫描目录列表
    /// - `options`：扫描选项
    ///
    /// # 返回值
    /// - `MeloResult<ScanProgressSnapshot>`：最终扫描报告快照
    pub async fn run_scan_and_wait(
        &self,
        library: LibraryService,
        runtime_tasks: Option<Arc<RuntimeTaskStore>>,
        roots: Vec<PathBuf>,
        options: ScanOptions,
    ) -> MeloResult<ScanProgressSnapshot> {
        let (tx, rx) = oneshot::channel();
        self.start(library, runtime_tasks, roots, options, Some(tx))?;
        rx.await
            .map_err(|_| MeloError::Message("scan_snapshot_missing".to_string()))
    }

    /// 原地原子更新当前快照。
    fn update_snapshot(&self, updater: impl FnOnce(&mut ScanProgressSnapshot)) {
        let mut guard = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(snap) = guard.latest.as_mut() {
            updater(snap);
        }
    }
}

/// 扫描单个根目录的磁盘发现函数（在 `spawn_blocking` 中运行以免阻塞 tokio worker）。
fn discover_root_files(root: &Path, cancel_flag: &AtomicBool) -> RootDiscovery {
    if !root.exists() {
        return RootDiscovery::Unavailable(format!(
            "root_missing_prune_skipped: {}",
            root.display()
        ));
    }
    if !root.is_dir() {
        return RootDiscovery::Unavailable(format!(
            "root_not_directory_prune_skipped: {}",
            root.display()
        ));
    }

    let incomplete =
        || RootDiscovery::Unavailable(format!("root_incomplete_prune_skipped: {}", root.display()));
    let mut files = Vec::new();
    // 任何路径未能完整枚举都不能证明缺失，包括挂载子树或权限错误。
    for result in walkdir::WalkDir::new(root)
        .follow_links(false)
        .follow_root_links(false)
    {
        if cancel_flag.load(Ordering::Relaxed) {
            break;
        }
        let Ok(entry) = result else {
            return incomplete();
        };
        if entry.file_type().is_symlink() {
            if entry.depth() == 0 {
                return incomplete();
            }
            continue;
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if !crate::domain::open::formats::is_supported_audio_path(path)
            || crate::domain::library::assets::is_staging(path)
        {
            continue;
        }
        let Some(path_text) = path.to_str() else {
            return incomplete();
        };
        let Ok(stats) = LibraryRepository::file_stats(path) else {
            return incomplete();
        };
        files.push(DiscoveredAudioFile {
            path: path.to_path_buf(),
            path_text: path_text.to_owned(),
            stats,
        });
    }

    if files.is_empty() {
        RootDiscovery::EmptyDirectory
    } else {
        RootDiscovery::Files(files)
    }
}

/// 在阻塞线程池中读取单首歌曲的音频标签、歌词与封面路径（互不影响，异常由调用方隔离记录）。
pub(super) fn read_assets(
    reader: &dyn MetadataReader,
    path: &Path,
) -> MeloResult<(
    crate::domain::library::metadata::SongMetadata,
    Option<String>,
    Option<PathBuf>,
)> {
    let mut metadata = reader.read(path)?;
    let mut lyrics_source_path = None;
    if let Some(resolved_lyrics) = crate::domain::library::assets::resolve_lyrics(path, &metadata) {
        metadata.lyrics = Some(resolved_lyrics.text);
        metadata.lyrics_source_kind = resolved_lyrics.source_kind;
        metadata.lyrics_format = Some(resolved_lyrics.format);
        lyrics_source_path = resolved_lyrics.source_path;
    } else {
        metadata.lyrics = None;
        metadata.lyrics_source_kind = LyricsSourceKind::None;
        metadata.lyrics_format = None;
    }
    let cover_path = crate::domain::library::assets::find_cover(path);
    Ok((metadata, lyrics_source_path, cover_path))
}

fn read_single_track(
    reader: Arc<dyn MetadataReader>,
    path: PathBuf,
    is_new: bool,
    fingerprint: FileStats,
) -> ReadTrackOutcome {
    let outcome = crate::domain::library::assets::safe_file(&path)
        .and_then(|_| read_assets(reader.as_ref(), &path));
    ReadTrackOutcome {
        path,
        is_new,
        fingerprint,
        result: outcome,
    }
}

/// 核心扫描任务执行体。
async fn execute_scan_job(
    manager: &LibraryScanManager,
    library: &LibraryService,
    runtime_tasks: Option<&RuntimeTaskStore>,
    roots: &[PathBuf],
    options: ScanOptions,
    cancel_flag: &Arc<AtomicBool>,
    started: Instant,
) -> MeloResult<()> {
    let repo = library.repository();
    let reader = library.metadata_reader();
    let pool = connect(library.settings()).await?;
    let concurrency = options.concurrency.clamp(1, 16);

    let source_label = if roots.len() == 1 {
        roots[0].to_string_lossy().into_owned()
    } else {
        format!("{} 个曲库目录", roots.len())
    };
    let task_handle = runtime_tasks.map(|store| store.start_scan(source_label, 0));

    let mut total_processed = 0usize;

    for root in roots {
        if cancel_flag.load(Ordering::Relaxed) {
            break;
        }

        let root_started = Instant::now();
        let norm_root = LibraryRepository::normalize_root_path(&root.to_string_lossy());
        let root_path = PathBuf::from(&norm_root);

        manager.update_snapshot(|snap| {
            snap.current_path = Some(norm_root.clone());
            snap.duration_ms = started.elapsed().as_millis() as u64;
        });

        let existing_fps = repo.list_song_fingerprints_under_root(&root_path).await?;
        let cancel_clone = Arc::clone(cancel_flag);
        let root_for_walk = root_path.clone();
        let discovery =
            tokio::task::spawn_blocking(move || discover_root_files(&root_for_walk, &cancel_clone))
                .await
                .map_err(|err| MeloError::Message(format!("scan_walk_join_failed: {err}")))?;

        let files = match discovery {
            RootDiscovery::Unavailable(warning) => {
                manager.update_snapshot(|snap| {
                    snap.warnings.push(warning.clone());
                    snap.duration_ms = started.elapsed().as_millis() as u64;
                });
                let _ = repo
                    .record_root_scan_result(
                        &norm_root,
                        &RootScanStatsUpdate {
                            duration_ms: root_started.elapsed().as_millis() as i64,
                            error_summary: Some(warning),
                            ..Default::default()
                        },
                    )
                    .await;
                continue;
            }
            RootDiscovery::EmptyDirectory => {
                // 掉盘保护：目录为空且数据库里原本有歌曲时，视为疑似卸载挂载点，绝不清空曲库索引。
                if !existing_fps.is_empty() {
                    let warning = format!(
                        "root_empty_mountpoint_prune_skipped: {} (existing_songs={})",
                        norm_root,
                        existing_fps.len()
                    );
                    manager.update_snapshot(|snap| {
                        snap.warnings.push(warning.clone());
                        snap.duration_ms = started.elapsed().as_millis() as u64;
                    });
                    let _ = repo
                        .record_root_scan_result(
                            &norm_root,
                            &RootScanStatsUpdate {
                                duration_ms: root_started.elapsed().as_millis() as i64,
                                error_summary: Some(warning),
                                ..Default::default()
                            },
                        )
                        .await;
                    continue;
                }
                Vec::new()
            }
            RootDiscovery::Files(files) => files,
        };

        if cancel_flag.load(Ordering::Relaxed) {
            break;
        }

        let discovered_in_root = files.len();
        manager.update_snapshot(|snap| {
            snap.discovered_count += discovered_in_root;
            snap.duration_ms = started.elapsed().as_millis() as u64;
        });

        let mut seen_paths = HashSet::with_capacity(files.len());
        let mut to_index: Vec<(PathBuf, bool, FileStats)> = Vec::new();
        let mut root_skipped = 0usize;

        for file in files {
            seen_paths.insert(file.path_text.clone());
            match existing_fps.get(&file.path_text) {
                Some(fp)
                    if options.mode == ScanMode::Incremental
                        && fp.file_size == file.stats.size
                        && fp.file_mtime == file.stats.mtime
                        && fp.scan_fingerprint == Some(file.stats.fingerprint) =>
                {
                    root_skipped += 1;
                }
                Some(_) => {
                    to_index.push((file.path, false, file.stats));
                }
                None => {
                    to_index.push((file.path, true, file.stats));
                }
            }
        }

        if root_skipped > 0 {
            total_processed += root_skipped;
            manager.update_snapshot(|snap| {
                snap.skipped_count += root_skipped;
                snap.processed_count += root_skipped;
                snap.duration_ms = started.elapsed().as_millis() as u64;
            });
            if let Some(handle) = &task_handle {
                handle.mark_indexing(total_processed, total_processed, Some(norm_root.clone()));
            }
        }

        let mut root_added = 0usize;
        let mut root_updated = 0usize;
        let mut root_errors = 0usize;
        let mut first_root_error: Option<String> = None;

        // 并发解析元数据，再串行复用单一 SQLite 连接池落库，避免 SQLite 锁争用同时打满 I/O。
        let mut read_stream = stream::iter(to_index)
            .map(|(path, is_new, fingerprint)| {
                let reader = Arc::clone(&reader);
                let cancel = Arc::clone(cancel_flag);
                async move {
                    if cancel.load(Ordering::Relaxed) {
                        return None;
                    }
                    let target = path.clone();
                    let outcome = tokio::task::spawn_blocking(move || {
                        read_single_track(reader, target, is_new, fingerprint)
                    })
                    .await
                    .unwrap_or_else(|e| ReadTrackOutcome {
                        path,
                        is_new,
                        fingerprint,
                        result: Err(MeloError::Message(format!("metadata_task_failed: {e}"))),
                    });
                    Some(outcome)
                }
            })
            .buffer_unordered(concurrency);

        while let Some(maybe_outcome) = read_stream.next().await {
            if cancel_flag.load(Ordering::Relaxed) {
                break;
            }
            let Some(outcome) = maybe_outcome else {
                continue;
            };

            let path_display = outcome.path.to_string_lossy().into_owned();
            let file_name = outcome
                .path
                .file_name()
                .and_then(|n| n.to_str())
                .map(str::to_string);

            let result = async {
                let (metadata, lyrics_source_path, cover_path) = outcome.result?;
                let _guard = library.lock_path(&outcome.path).await?;
                repo.upsert_song_with_fingerprint(
                    &pool,
                    &outcome.path,
                    &metadata,
                    lyrics_source_path.as_deref(),
                    cover_path.as_deref(),
                    outcome.fingerprint,
                )
                .await
            }
            .await;
            total_processed += 1;
            manager.update_snapshot(|snap| {
                snap.processed_count += 1;
                snap.current_path = Some(path_display.clone());
                snap.duration_ms = started.elapsed().as_millis() as u64;
                match result {
                    Ok(_) if outcome.is_new => {
                        root_added += 1;
                        snap.added_count += 1;
                    }
                    Ok(_) => {
                        root_updated += 1;
                        snap.updated_count += 1;
                    }
                    Err(err) => {
                        root_errors += 1;
                        snap.error_count += 1;
                        let msg = err.to_string();
                        first_root_error.get_or_insert_with(|| format!("{path_display}: {msg}"));
                        if snap.errors.len() < MAX_RECORDED_SCAN_ERRORS {
                            snap.errors.push(ScanErrorItem {
                                path: path_display,
                                error: msg,
                            });
                        }
                    }
                }
            });

            if let Some(handle) = &task_handle
                && (total_processed == 1 || total_processed.is_multiple_of(25))
            {
                handle.mark_indexing(total_processed, total_processed, file_name);
            }
        }

        if cancel_flag.load(Ordering::Relaxed) {
            break;
        }

        // 失效文件清理（仅在未取消且通过掉盘预检时执行）。
        let mut root_pruned = 0usize;
        if options.prune_missing && !existing_fps.is_empty() {
            let missing: Vec<_> = existing_fps
                .iter()
                .filter(|(path, _)| !seen_paths.contains(*path))
                .map(|(path, fp)| (PathBuf::from(path), fp.song_id))
                .collect();
            let missing_ids: Vec<_> = missing.iter().map(|(_, id)| *id).collect();
            // 子挂载卸载后父目录仍可能存在，故要求同一目录中至少还有一首成功枚举的歌曲。
            // 整个目录消失和大批缺失一律留待人工确认，不能让外键级联清掉历史记录。
            let uncertain = if missing.is_empty() {
                false
            } else if missing.len() > existing_fps.len() / 2 {
                true
            } else {
                tokio::task::spawn_blocking(move ||{
                    let live_dirs:HashSet<_>=seen_paths.iter().filter_map(|p|Path::new(p).parent()).collect();
                    missing.iter().any(|(path,_)|{
                        path.parent().is_none_or(|p| !live_dirs.contains(p) || !p.is_dir())
                        || !matches!(path.symlink_metadata(), Err(e) if e.kind()==std::io::ErrorKind::NotFound)
                    })
                }).await.unwrap_or(true)
            };
            if !missing_ids.is_empty() && (uncertain || root_errors != 0) {
                let warning = format!(
                    "root_suspicious_prune_skipped: {norm_root} ({})",
                    missing_ids.len()
                );
                manager.update_snapshot(|snap| snap.warnings.push(warning.clone()));
                first_root_error.get_or_insert(warning);
            } else if !missing_ids.is_empty() && !cancel_flag.load(Ordering::Acquire) {
                let deleted = repo.delete_songs_by_ids(&missing_ids).await?;
                root_pruned = deleted as usize;
                manager.update_snapshot(|snap| {
                    snap.pruned_count += root_pruned;
                    snap.duration_ms = started.elapsed().as_millis() as u64;
                });
            }
        }

        let _ = repo
            .record_root_scan_result(
                &norm_root,
                &RootScanStatsUpdate {
                    duration_ms: root_started.elapsed().as_millis() as i64,
                    added: root_added as u64,
                    updated: root_updated as u64,
                    skipped: root_skipped as u64,
                    pruned: root_pruned as u64,
                    errors: root_errors as u64,
                    error_summary: first_root_error,
                },
            )
            .await;

        library.emit_event(LibraryEvent::ScanCompleted {
            queued_count: root_added + root_updated + root_skipped,
            source_label: norm_root,
        });
    }

    let cancelled = cancel_flag.load(Ordering::Relaxed);
    manager.update_snapshot(|snap| {
        snap.status = if cancelled {
            ScanJobStatus::Cancelled
        } else {
            ScanJobStatus::Completed
        };
        snap.current_path = None;
        snap.finished_at = Some(crate::core::db::now_text());
        snap.duration_ms = started.elapsed().as_millis() as u64;
    });

    if let Some(handle) = &task_handle {
        if cancelled {
            handle.mark_failed("scan_cancelled".to_string());
        } else {
            handle.mark_completed(total_processed);
        }
    }

    Ok(())
}
