//! 后台按需声学指纹计算调度器、进度快照管理与批处理执行器。

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sqlx::Row;
use tokio::sync::watch;
use uuid::Uuid;

use crate::core::config::settings::Settings;
use crate::core::db::connection::connect;
use crate::core::error::{MeloError, MeloResult};

use super::codec::{compute_chromaprint_from_path, decompress_chromaprint_base64};
use super::store::{
    ExtractedTagFingerprint, save_computed_fingerprint, save_extracted_tag_fingerprint,
};
use super::types::{
    AcousticCacheVersion, CachedAcousticEdges, ComputedFingerprint, FingerprintComputeOptions,
    FingerprintJobSnapshot, FingerprintJobStatus,
};

/// 后台按需声学指纹计算调度器（防并发重入、进度快照、取消信号与优雅停机等待）。
#[derive(Clone)]
pub struct FingerprintManager {
    inner: Arc<Mutex<FingerprintManagerState>>,
}

struct FingerprintManagerState {
    running: bool,
    cancel_flag: Option<Arc<AtomicBool>>,
    latest: Option<FingerprintJobSnapshot>,
    completion: Option<watch::Receiver<bool>>,
    acoustic_edge_cache: Option<CachedAcousticEdges>,
}

impl Default for FingerprintManager {
    fn default() -> Self {
        Self::new()
    }
}

impl FingerprintManager {
    /// 创建空闲态后台指纹计算调度器。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Self`：调度器实例
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(FingerprintManagerState {
                running: false,
                cancel_flag: None,
                latest: None,
                completion: None,
                acoustic_edge_cache: None,
            })),
        }
    }

    pub(super) fn get_cached_acoustic_edges(
        &self,
        version: &AcousticCacheVersion,
        min_similarity: f64,
    ) -> Option<Vec<(i64, i64, f64)>> {
        let guard = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        let cached = guard.acoustic_edge_cache.as_ref()?;
        if cached.version == *version && cached.floor_similarity <= min_similarity + 1e-6 {
            Some(cached.edges.clone())
        } else {
            None
        }
    }

    pub(super) fn store_cached_acoustic_edges(
        &self,
        version: AcousticCacheVersion,
        floor_similarity: f64,
        edges: Vec<(i64, i64, f64)>,
    ) {
        let mut guard = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        guard.acoustic_edge_cache = Some(CachedAcousticEdges {
            version,
            floor_similarity,
            edges,
        });
    }

    /// 返回当前是否有指纹计算任务正在运行。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `bool`：运行中返回 `true`
    pub fn is_running(&self) -> bool {
        self.inner.lock().unwrap_or_else(|p| p.into_inner()).running
    }

    /// 返回当前或最近一次指纹计算任务的进度快照。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Option<FingerprintJobSnapshot>`：进度快照
    pub fn snapshot(&self) -> Option<FingerprintJobSnapshot> {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .latest
            .clone()
    }

    /// 请求取消正在进行的后台指纹计算任务。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `bool`：存在活跃任务并成功发出取消信号时返回 `true`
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

    /// 优雅停机时取消活跃任务并最多等待指定时长结束。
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
            flag.store(true, Ordering::SeqCst);
            match &guard.completion {
                Some(rx) => rx.clone(),
                None => return,
            }
        };
        if *completion.borrow() {
            return;
        }
        let _ = tokio::time::timeout(timeout, async move {
            while !*completion.borrow() {
                if completion.changed().await.is_err() {
                    break;
                }
            }
        })
        .await;
    }

    /// 启动后台低优先级声学指纹批算任务（若已有任务在运行，返回当前快照避免重入）。
    ///
    /// # 参数
    /// - `settings`：全局配置
    /// - `options`：过滤、限额与是否强制重算选项
    ///
    /// # 返回值
    /// - `FingerprintJobSnapshot`：已启动或正在运行的任务快照
    pub fn start_background_compute(
        &self,
        settings: Settings,
        options: FingerprintComputeOptions,
    ) -> FingerprintJobSnapshot {
        let mut guard = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        if guard.running
            && let Some(existing) = &guard.latest
        {
            return existing.clone();
        }

        let job_id = Uuid::new_v4().to_string();
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let (done_tx, done_rx) = watch::channel(false);
        let initial = FingerprintJobSnapshot {
            job_id: job_id.clone(),
            status: FingerprintJobStatus::Running,
            started_at: crate::core::db::now_text(),
            finished_at: None,
            elapsed_ms: 0,
            total: 0,
            processed: 0,
            computed: 0,
            skipped: 0,
            failed: 0,
            current_title: None,
            last_error: None,
        };

        guard.running = true;
        guard.cancel_flag = Some(cancel_flag.clone());
        guard.latest = Some(initial.clone());
        guard.completion = Some(done_rx);
        drop(guard);

        let manager = self.clone();
        tokio::spawn(async move {
            let started = Instant::now();
            let outcome =
                run_fingerprint_batch(&settings, &options, &cancel_flag, &manager, started).await;

            let finished_at = crate::core::db::now_text();
            let elapsed_ms = started.elapsed().as_millis() as u64;
            let mut guard = manager.inner.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(snap) = guard.latest.as_mut() {
                snap.elapsed_ms = elapsed_ms;
                snap.finished_at = Some(finished_at);
                snap.current_title = None;
                match outcome {
                    Ok(cancelled) => {
                        snap.status = if cancelled {
                            FingerprintJobStatus::Cancelled
                        } else {
                            FingerprintJobStatus::Completed
                        };
                    }
                    Err(err) => {
                        snap.status = FingerprintJobStatus::Failed;
                        snap.last_error = Some(err.to_string());
                    }
                }
            }
            guard.running = false;
            guard.cancel_flag = None;
            let _ = done_tx.send(true);
        });

        initial
    }

    fn update_snapshot<F>(&self, updater: F)
    where
        F: FnOnce(&mut FingerprintJobSnapshot),
    {
        let mut guard = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(snap) = guard.latest.as_mut() {
            updater(snap);
        }
    }
}

/// 同步执行一次批量声学指纹计算（供 CLI 命令与集成测试直接等待完成）。
///
/// # 参数
/// - `settings`：全局配置
/// - `options`：过滤、限额与是否强制重算选项
///
/// # 返回值
/// - `MeloResult<FingerprintJobSnapshot>`：完成后的任务快照
pub async fn run_fingerprint_compute_sync(
    settings: &Settings,
    options: &FingerprintComputeOptions,
) -> MeloResult<FingerprintJobSnapshot> {
    let manager = FingerprintManager::new();
    let cancel_flag = Arc::new(AtomicBool::new(false));
    let started = Instant::now();
    {
        let mut guard = manager.inner.lock().unwrap_or_else(|p| p.into_inner());
        guard.running = true;
        guard.latest = Some(FingerprintJobSnapshot {
            job_id: Uuid::new_v4().to_string(),
            status: FingerprintJobStatus::Running,
            started_at: crate::core::db::now_text(),
            finished_at: None,
            elapsed_ms: 0,
            total: 0,
            processed: 0,
            computed: 0,
            skipped: 0,
            failed: 0,
            current_title: None,
            last_error: None,
        });
    }

    let cancelled =
        run_fingerprint_batch(settings, options, &cancel_flag, &manager, started).await?;
    let mut snap = manager
        .snapshot()
        .ok_or_else(|| MeloError::Message("missing_fingerprint_snapshot".to_string()))?;
    snap.elapsed_ms = started.elapsed().as_millis() as u64;
    snap.finished_at = Some(crate::core::db::now_text());
    snap.current_title = None;
    snap.status = if cancelled {
        FingerprintJobStatus::Cancelled
    } else {
        FingerprintJobStatus::Completed
    };
    Ok(snap)
}

/// 实际执行批量指纹计算的并发工作协程（低优先级并发上限 1..=3，避免打满 CPU 影响音频播放）。
async fn run_fingerprint_batch(
    settings: &Settings,
    options: &FingerprintComputeOptions,
    cancel_flag: &Arc<AtomicBool>,
    manager: &FingerprintManager,
    started: Instant,
) -> MeloResult<bool> {
    let pool = connect(settings).await?;

    let force_flag = if options.force { 1i64 } else { 0i64 };
    let limit_i64 = options.limit.map(|v| v as i64).unwrap_or(-1);
    let rows = sqlx::query(
        "SELECT s.id, s.title, s.path, s.file_mtime, s.file_size
         FROM songs s
         LEFT JOIN song_fingerprints sf ON sf.song_id = s.id
         WHERE (? = 1 OR sf.fingerprint_raw IS NULL OR sf.file_mtime != s.file_mtime)
           AND (? IS NULL OR s.root_id = ?)
         ORDER BY s.id ASC
         LIMIT ?",
    )
    .bind(force_flag)
    .bind(options.root_id)
    .bind(options.root_id)
    .bind(limit_i64)
    .fetch_all(&pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    let total = rows.len() as u64;
    manager.update_snapshot(|s| {
        s.total = total;
        s.elapsed_ms = started.elapsed().as_millis() as u64;
    });

    if rows.is_empty() {
        return Ok(false);
    }

    // 低优先级并发度：最多占一半 CPU 且封顶 3 线程，确保后台计算不干扰前台播放与 UI
    let concurrency = std::thread::available_parallelism()
        .map(|n| (n.get() / 2).clamp(1, 3))
        .unwrap_or(2);

    enum BatchFingerprintOutcome {
        TagExtracted(ExtractedTagFingerprint),
        Computed {
            acoustid_id: Option<String>,
            computed: ComputedFingerprint,
        },
        Skipped,
        Failed(String),
    }

    let force_recompute = options.force;
    let mut cursor = 0usize;
    while cursor < rows.len() {
        if cancel_flag.load(Ordering::SeqCst) {
            return Ok(true);
        }

        let batch_end = (cursor + concurrency).min(rows.len());
        let mut handles = Vec::with_capacity(batch_end - cursor);

        for row in &rows[cursor..batch_end] {
            let db_err = |err: sqlx::Error| MeloError::Message(err.to_string());
            let song_id: i64 = row.try_get("id").map_err(db_err)?;
            let title: String = row.try_get("title").map_err(db_err)?;
            let path = PathBuf::from(row.try_get::<String, _>("path").map_err(db_err)?);
            let file_mtime: i64 = row.try_get("file_mtime").map_err(db_err)?;
            let file_size: i64 = row.try_get("file_size").map_err(db_err)?;

            manager.update_snapshot(|s| {
                s.current_title = Some(title.clone());
                s.elapsed_ms = started.elapsed().as_millis() as u64;
            });

            handles.push(tokio::task::spawn_blocking(move || {
                if !path.exists() {
                    return (
                        song_id,
                        title,
                        file_mtime,
                        file_size,
                        BatchFingerprintOutcome::Skipped,
                    );
                }

                // 两级策略：非强制重算时先极速只读文件头提取已有 ACOUSTID_FINGERPRINT（免去 120s 解码），
                // 仅在缺失或非合法指纹时回落到纯 Rust symphonia + rusty-chromaprint 解码计算。
                let mut extracted_acoustid_id = None;
                if let Ok((tag_id, tag_fp)) =
                    crate::domain::library::lofty_reader::LoftyMetadataReader::read_acoustid_tags(
                        &path,
                    )
                {
                    extracted_acoustid_id = tag_id;
                    if !force_recompute
                        && let Some(fp_text) = tag_fp
                        && let Some((alg_ver, raw)) = decompress_chromaprint_base64(&fp_text)
                        && !raw.is_empty()
                    {
                        return (
                            song_id,
                            title,
                            file_mtime,
                            file_size,
                            BatchFingerprintOutcome::TagExtracted(ExtractedTagFingerprint {
                                acoustid_id: extracted_acoustid_id,
                                compressed_base64: fp_text,
                                raw_subfingerprints: raw,
                                algorithm_version: alg_ver,
                            }),
                        );
                    }
                }

                let outcome = match compute_chromaprint_from_path(&path) {
                    Ok(computed) => BatchFingerprintOutcome::Computed {
                        acoustid_id: extracted_acoustid_id,
                        computed,
                    },
                    Err(MeloError::Message(msg)) if msg == "audio_too_short_for_chromaprint" => {
                        // 短于 Chromaprint 最小窗口（约 3 秒）的音效或 Interlude 记为跳过而非失败
                        BatchFingerprintOutcome::Skipped
                    }
                    Err(err) => BatchFingerprintOutcome::Failed(err.to_string()),
                };
                (song_id, title, file_mtime, file_size, outcome)
            }));
        }

        for handle in handles {
            match handle.await {
                Ok((
                    song_id,
                    _title,
                    file_mtime,
                    file_size,
                    BatchFingerprintOutcome::TagExtracted(extracted),
                )) => {
                    match save_extracted_tag_fingerprint(
                        &pool, song_id, &extracted, file_mtime, file_size,
                    )
                    .await
                    {
                        Ok(()) => {
                            manager.update_snapshot(|s| {
                                s.processed += 1;
                                s.computed += 1;
                                s.elapsed_ms = started.elapsed().as_millis() as u64;
                            });
                        }
                        Err(err) => {
                            manager.update_snapshot(|s| {
                                s.processed += 1;
                                s.failed += 1;
                                s.last_error = Some(err.to_string());
                                s.elapsed_ms = started.elapsed().as_millis() as u64;
                            });
                        }
                    }
                }
                Ok((
                    song_id,
                    _title,
                    file_mtime,
                    file_size,
                    BatchFingerprintOutcome::Computed {
                        acoustid_id,
                        computed,
                    },
                )) => {
                    match save_computed_fingerprint(
                        &pool,
                        song_id,
                        acoustid_id.as_deref(),
                        &computed,
                        file_mtime,
                        file_size,
                    )
                    .await
                    {
                        Ok(()) => {
                            manager.update_snapshot(|s| {
                                s.processed += 1;
                                s.computed += 1;
                                s.elapsed_ms = started.elapsed().as_millis() as u64;
                            });
                        }
                        Err(err) => {
                            manager.update_snapshot(|s| {
                                s.processed += 1;
                                s.failed += 1;
                                s.last_error = Some(err.to_string());
                                s.elapsed_ms = started.elapsed().as_millis() as u64;
                            });
                        }
                    }
                }
                Ok((_song_id, _title, _mtime, _size, BatchFingerprintOutcome::Skipped)) => {
                    manager.update_snapshot(|s| {
                        s.processed += 1;
                        s.skipped += 1;
                        s.elapsed_ms = started.elapsed().as_millis() as u64;
                    });
                }
                Ok((_song_id, title, _mtime, _size, BatchFingerprintOutcome::Failed(err_msg))) => {
                    manager.update_snapshot(|s| {
                        s.processed += 1;
                        s.failed += 1;
                        s.last_error = Some(format!("{title}: {err_msg}"));
                        s.elapsed_ms = started.elapsed().as_millis() as u64;
                    });
                }
                Err(join_err) => {
                    manager.update_snapshot(|s| {
                        s.processed += 1;
                        s.failed += 1;
                        s.last_error = Some(join_err.to_string());
                        s.elapsed_ms = started.elapsed().as_millis() as u64;
                    });
                }
            }
        }

        cursor = batch_end;
        // 让出调度片，避免长批次计算占满事件循环
        tokio::task::yield_now().await;
    }

    Ok(cancel_flag.load(Ordering::SeqCst))
}
