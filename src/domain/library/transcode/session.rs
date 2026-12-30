//! 实时边转边推会话状态、共享流读取器、Seek 管道流与整曲落盘后台任务。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::body::Bytes;
use futures_util::stream;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::sync::{Notify, watch};
use uuid::Uuid;

use crate::core::error::{MeloError, MeloResult};

use super::cache::{evict_lru_if_needed, is_valid_cached_file, touch_cache_mtime};
use super::ffmpeg::{build_streaming_ffmpeg_command, run_ffmpeg_to_m4a_file};
use super::scheduler::TranscoderInner;
use super::types::{AudioByteStream, StreamFormat, StreamQuality, TranscodeKey};

/// 实时流式块读取尺寸（16 KiB，兼顾极低首字节延迟与系统调用效率）。
const LIVE_CHUNK_BYTES: usize = 16 * 1024;

/// 整曲落盘（M4A）singleflight 状态。
pub(super) type FileInFlightResult = Result<PathBuf, String>;
pub(super) type FileInFlightMap =
    HashMap<TranscodeKey, watch::Receiver<Option<FileInFlightResult>>>;

/// 实时边转边推（Opus / MP3）进度状态机。
#[derive(Debug, Clone)]
pub(super) enum LiveState {
    Writing {
        bytes_written: u64,
    },
    Finished {
        final_path: PathBuf,
        total_bytes: u64,
    },
    Failed(String),
}

/// 活跃中的实时转码共享会话（多订阅者共享同一份增长中的页缓存临时文件）。
#[derive(Clone)]
pub(super) struct LiveSession {
    pub(super) tmp_path: PathBuf,
    pub(super) final_path: PathBuf,
    pub(super) rx: watch::Receiver<LiveState>,
    pub(super) active_readers: Arc<AtomicUsize>,
    pub(super) cancel_notify: Arc<Notify>,
}

pub(super) type LiveInFlightMap = HashMap<TranscodeKey, LiveSession>;

/// 实时流读者引用计数守卫：离开作用域时自动递减计数，并在归零时通知后台取消 `ffmpeg`。
pub(super) struct LiveReaderGuard {
    pub(super) active_readers: Arc<AtomicUsize>,
    pub(super) cancel_notify: Arc<Notify>,
}

impl Drop for LiveReaderGuard {
    fn drop(&mut self) {
        if self.active_readers.fetch_sub(1, Ordering::AcqRel) == 1 {
            self.cancel_notify.notify_waiters();
        }
    }
}

/// 后台运行 `ffmpeg ... pipe:1`，将音频流实时刷入页缓存临时文件并通知全部订阅者，结束后原子落盘缓存。
#[allow(clippy::too_many_arguments)]
pub(super) async fn execute_live_tee_job(
    inner: Arc<TranscoderInner>,
    ffmpeg_path: PathBuf,
    source_path: PathBuf,
    session: LiveSession,
    mut writer: tokio::fs::File,
    tx: watch::Sender<LiveState>,
    key: TranscodeKey,
    source_sample_rate: Option<u32>,
) {
    let outcome: Result<u64, String> = async {
        // 等待全局并发许可，同时监听全部读者是否已断开。
        let _permit = tokio::select! {
            permit = inner.semaphore.clone().acquire_owned() => {
                permit.map_err(|_| "stream_transcode_semaphore_closed".to_string())?
            }
            _ = wait_until_no_readers(&session) => {
                return Err("stream_transcode_client_disconnected".to_string());
            }
        };

        // 拿到信号量前若已被其他路径落盘，直接复用。
        if is_valid_cached_file(&session.final_path).await {
            touch_cache_mtime(&session.final_path);
            let len = tokio::fs::metadata(&session.final_path)
                .await
                .map(|m| m.len())
                .unwrap_or(0);
            return Ok(len);
        }

        let bitrate_kbps = key.format.bitrate_kbps(key.quality).unwrap_or(160);
        let mut cmd = build_streaming_ffmpeg_command(
            &ffmpeg_path,
            &source_path,
            bitrate_kbps,
            key.format,
            source_sample_rate,
            None,
        );
        let mut child = cmd
            .spawn()
            .map_err(|err| format!("stream_transcode_spawn_failed:{err}"))?;
        let mut stdout = child
            .stdout
            .take()
            .ok_or_else(|| "stream_transcode_missing_stdout".to_string())?;
        let stderr = child.stderr.take();
        let stderr_task = tokio::spawn(async move {
            let mut buf = Vec::new();
            if let Some(mut err_pipe) = stderr {
                let _ = err_pipe.read_to_end(&mut buf).await;
            }
            String::from_utf8_lossy(&buf).into_owned()
        });

        let deadline = tokio::time::Instant::now() + inner.timeout;
        let mut buf = vec![0u8; LIVE_CHUNK_BYTES];
        let mut total_written: u64 = 0;

        loop {
            let read_res = tokio::select! {
                res = stdout.read(&mut buf) => res,
                _ = tokio::time::sleep_until(deadline) => {
                    let _ = child.kill().await;
                    return Err(format!("stream_transcode_timeout:{}s", inner.timeout.as_secs()));
                }
                _ = wait_until_no_readers(&session) => {
                    // 全部客户端（含预热）均已释放：立刻中止子进程，防止连切歌浪费 CPU。
                    let _ = child.kill().await;
                    return Err("stream_transcode_client_disconnected".to_string());
                }
            };

            let n = read_res.map_err(|err| format!("stream_transcode_read_failed:{err}"))?;
            if n == 0 {
                break;
            }
            writer
                .write_all(&buf[..n])
                .await
                .map_err(|err| format!("stream_transcode_write_failed:{err}"))?;
            total_written = total_written.saturating_add(n as u64);
            let _ = tx.send(LiveState::Writing {
                bytes_written: total_written,
            });
        }

        writer
            .flush()
            .await
            .map_err(|err| format!("stream_transcode_flush_failed:{err}"))?;
        drop(writer);

        let status = tokio::time::timeout_at(deadline, child.wait())
            .await
            .map_err(|_| format!("stream_transcode_timeout:{}s", inner.timeout.as_secs()))?
            .map_err(|err| format!("stream_transcode_wait_failed:{err}"))?;
        let stderr_text = stderr_task.await.unwrap_or_default();

        if !status.success() {
            let detail = stderr_text.trim();
            let brief: String = if detail.is_empty() {
                format!("exit_status={status}")
            } else {
                detail.chars().take(240).collect()
            };
            tracing::warn!(
                target: "melo::stream",
                source = %source_path.display(),
                format = key.format.as_str(),
                detail = %brief,
                "ffmpeg_live_transcode_failed"
            );
            return Err(format!("stream_transcode_failed:{brief}"));
        }

        if total_written == 0 {
            return Err("stream_transcode_empty_output".to_string());
        }

        if let Err(err) = tokio::fs::rename(&session.tmp_path, &session.final_path).await
            && !is_valid_cached_file(&session.final_path).await
        {
            return Err(format!("stream_transcode_rename_failed:{err}"));
        }

        evict_lru_if_needed(&inner, &session.final_path).await;
        Ok(total_written)
    }
    .await;

    match outcome {
        Ok(total_bytes) => {
            let _ = tx.send(LiveState::Finished {
                final_path: session.final_path.clone(),
                total_bytes,
            });
        }
        Err(err) => {
            let _ = tokio::fs::remove_file(&session.tmp_path).await;
            let _ = tx.send(LiveState::Failed(err));
        }
    }

    if let Ok(mut map) = inner.live_in_flight.lock() {
        map.remove(&key);
    }
}

/// 等待实时会话的活跃读者计数归零。
async fn wait_until_no_readers(session: &LiveSession) {
    loop {
        if session.active_readers.load(Ordering::Acquire) == 0 {
            return;
        }
        session.cancel_notify.notified().await;
    }
}

/// 打开实时共享会话的只读流式读取器：顺着 OS 页缓存增量读取并实时 yield 给 HTTP 响应。
pub(super) async fn open_live_session_reader(
    session: LiveSession,
    guard: LiveReaderGuard,
) -> MeloResult<AudioByteStream> {
    // 优先打开 tmp_path；若恰好在此时被原子 rename，回退打开 final_path，彻底消除竞态窗口。
    let file = match tokio::fs::File::open(&session.tmp_path).await {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            tokio::fs::File::open(&session.final_path)
                .await
                .map_err(|open_err| {
                    MeloError::Message(format!("stream_live_reader_open_failed:{open_err}"))
                })?
        }
        Err(err) => {
            return Err(MeloError::Message(format!(
                "stream_live_reader_open_failed:{err}"
            )));
        }
    };

    struct ReaderState {
        file: tokio::fs::File,
        pos: u64,
        rx: watch::Receiver<LiveState>,
        _guard: LiveReaderGuard,
    }

    let state = ReaderState {
        file,
        pos: 0,
        rx: session.rx.clone(),
        _guard: guard,
    };

    let byte_stream = stream::unfold(state, |mut st| async move {
        let mut buf = vec![0u8; 32 * 1024];
        loop {
            let (available, finished, failed) = match &*st.rx.borrow() {
                LiveState::Writing { bytes_written } => (*bytes_written, false, None),
                LiveState::Finished { total_bytes, .. } => (*total_bytes, true, None),
                LiveState::Failed(msg) => (0, true, Some(msg.clone())),
            };

            if let Some(msg) = failed {
                return Some((Err(std::io::Error::other(msg)), st));
            }

            if st.pos < available {
                let to_read = ((available - st.pos) as usize).min(buf.len());
                if let Err(err) = st.file.seek(std::io::SeekFrom::Start(st.pos)).await {
                    return Some((Err(err), st));
                }
                match st.file.read(&mut buf[..to_read]).await {
                    Ok(0) => {
                        if finished {
                            return None;
                        }
                    }
                    Ok(n) => {
                        st.pos = st.pos.saturating_add(n as u64);
                        return Some((Ok(Bytes::copy_from_slice(&buf[..n])), st));
                    }
                    Err(err) => return Some((Err(err), st)),
                }
            }

            if finished {
                return None;
            }

            if st.rx.changed().await.is_err() {
                return None;
            }
        }
    });

    Ok(Box::pin(byte_stream))
}

/// 启动带输入级 `-ss` 偏移的实时 Seek 管道流：等待首块就绪后立刻流式交付，客户端断开即杀掉 `ffmpeg`。
pub(super) async fn open_seek_pipe_stream(
    inner: Arc<TranscoderInner>,
    ffmpeg_path: PathBuf,
    source_path: PathBuf,
    quality: StreamQuality,
    format: StreamFormat,
    source_sample_rate: Option<u32>,
    offset_seconds: f64,
) -> MeloResult<AudioByteStream> {
    let permit = inner
        .semaphore
        .clone()
        .acquire_owned()
        .await
        .map_err(|_| MeloError::Message("stream_transcode_semaphore_closed".to_string()))?;

    let bitrate_kbps = format.bitrate_kbps(quality).unwrap_or(160);
    let mut cmd = build_streaming_ffmpeg_command(
        &ffmpeg_path,
        &source_path,
        bitrate_kbps,
        format,
        source_sample_rate,
        Some(offset_seconds),
    );
    let mut child = cmd
        .spawn()
        .map_err(|err| MeloError::Message(format!("stream_transcode_spawn_failed:{err}")))?;
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| MeloError::Message("stream_transcode_missing_stdout".to_string()))?;
    let stderr = child.stderr.take();

    let deadline = tokio::time::Instant::now() + inner.timeout;
    let mut first_buf = vec![0u8; LIVE_CHUNK_BYTES];
    let first_n = tokio::time::timeout_at(deadline, stdout.read(&mut first_buf))
        .await
        .map_err(|_| {
            MeloError::Message(format!(
                "stream_transcode_timeout:{}s",
                inner.timeout.as_secs()
            ))
        })?
        .map_err(|err| MeloError::Message(format!("stream_transcode_read_failed:{err}")))?;

    if first_n == 0 {
        let mut stderr_buf = Vec::new();
        if let Some(mut err_pipe) = stderr {
            let _ = err_pipe.read_to_end(&mut stderr_buf).await;
        }
        let _ = child.wait().await;
        let detail = String::from_utf8_lossy(&stderr_buf);
        let brief: String = detail.trim().chars().take(240).collect();
        return Err(MeloError::Message(if brief.is_empty() {
            "stream_transcode_empty_output".to_string()
        } else {
            format!("stream_transcode_failed:{brief}")
        }));
    }

    // 后台排空 stderr，防止子进程在长时间流式输出时因 stderr 管道写满阻塞。
    if let Some(mut err_pipe) = stderr {
        tokio::spawn(async move {
            let mut sink = Vec::new();
            let _ = err_pipe.read_to_end(&mut sink).await;
        });
    }

    struct SeekPipeState {
        first_chunk: Option<Bytes>,
        stdout: tokio::process::ChildStdout,
        child: tokio::process::Child,
        deadline: tokio::time::Instant,
        _permit: tokio::sync::OwnedSemaphorePermit,
    }

    let state = SeekPipeState {
        first_chunk: Some(Bytes::copy_from_slice(&first_buf[..first_n])),
        stdout,
        child,
        deadline,
        _permit: permit,
    };

    let byte_stream = stream::unfold(state, |mut st| async move {
        if let Some(chunk) = st.first_chunk.take() {
            return Some((Ok(chunk), st));
        }
        let mut buf = vec![0u8; LIVE_CHUNK_BYTES];
        match tokio::time::timeout_at(st.deadline, st.stdout.read(&mut buf)).await {
            Ok(Ok(0)) => {
                let _ = st.child.wait().await;
                None
            }
            Ok(Ok(n)) => Some((Ok(Bytes::copy_from_slice(&buf[..n])), st)),
            Ok(Err(err)) => Some((Err(err), st)),
            Err(_) => {
                let _ = st.child.kill().await;
                Some((
                    Err(std::io::Error::new(
                        std::io::ErrorKind::TimedOut,
                        "stream_seek_timeout",
                    )),
                    st,
                ))
            }
        }
    });

    Ok(Box::pin(byte_stream))
}

/// 在独立后台任务内获取全局并发许可、执行整曲 `ffmpeg` 原子落盘并触发 LRU 淘汰（用于 M4A）。
pub(super) async fn execute_blocking_file_job(
    inner: Arc<TranscoderInner>,
    ffmpeg_path: PathBuf,
    source_path: PathBuf,
    final_path: PathBuf,
    key: TranscodeKey,
    source_sample_rate: Option<u32>,
) -> FileInFlightResult {
    let _permit = inner
        .semaphore
        .clone()
        .acquire_owned()
        .await
        .map_err(|_| "stream_transcode_semaphore_closed".to_string())?;

    if is_valid_cached_file(&final_path).await {
        touch_cache_mtime(&final_path);
        return Ok(final_path);
    }

    tokio::fs::create_dir_all(&inner.cache_dir)
        .await
        .map_err(|err| format!("stream_transcode_cache_dir_failed:{err}"))?;

    let tmp_path = inner.cache_dir.join(format!(
        ".tmp-{}.{}",
        Uuid::new_v4(),
        key.format.extension()
    ));
    let bitrate_kbps = key.format.bitrate_kbps(key.quality).unwrap_or(192);

    let run = run_ffmpeg_to_m4a_file(
        &ffmpeg_path,
        &source_path,
        &tmp_path,
        bitrate_kbps,
        source_sample_rate,
        inner.timeout,
    )
    .await;

    if let Err(err) = run {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(err);
    }

    if !is_valid_cached_file(&tmp_path).await {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err("stream_transcode_empty_output".to_string());
    }

    if let Err(err) = tokio::fs::rename(&tmp_path, &final_path).await {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        if is_valid_cached_file(&final_path).await {
            return Ok(final_path);
        }
        return Err(format!("stream_transcode_rename_failed:{err}"));
    }

    evict_lru_if_needed(&inner, &final_path).await;
    Ok(final_path)
}
