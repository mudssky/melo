//! 按需音频转码调度器 `StreamTranscoder`、格式择优与并发单飞编排。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use tokio::sync::{Notify, Semaphore, watch};
use uuid::Uuid;

use crate::core::config::settings::Settings;
use crate::core::error::{MeloError, MeloResult};

use super::cache::{is_valid_cached_file, touch_cache_mtime};
use super::ffmpeg::{FfmpegBinary, probe_ffmpeg};
use super::session::{
    FileInFlightMap, LiveInFlightMap, LiveReaderGuard, LiveSession, LiveState,
    execute_blocking_file_job, execute_live_tee_job, open_live_session_reader,
    open_seek_pipe_stream,
};
use super::types::{
    PrewarmStatus, StreamDeliveryMode, StreamFormat, StreamQuality, StreamResolution, TranscodeKey,
    TranscodeRequest, should_passthrough,
};

pub(super) struct TranscoderInner {
    transcode_enabled: bool,
    ffmpeg: RwLock<Option<FfmpegBinary>>,
    pub(super) cache_dir: PathBuf,
    pub(super) max_bytes: u64,
    pub(super) timeout: Duration,
    pub(super) semaphore: Arc<Semaphore>,
    prewarm_semaphore: Arc<Semaphore>,
    file_in_flight: Mutex<FileInFlightMap>,
    pub(super) live_in_flight: Mutex<LiveInFlightMap>,
    pub(super) evict_lock: tokio::sync::Mutex<()>,
}

/// 服务端按需音频转码、实时低延迟流式推送与 LRU 磁盘缓存调度器。
///
/// 具备以下并发与容错约束：
/// - `Opus` / `Mp3` 未命中缓存时走实时管道流，同时 Tee 写入临时文件并原子 `rename` 落盘，首字节延迟 < 100ms；
/// - 同 `(song_id, file_mtime, file_size, quality, format)` 并发请求走 singleflight 共享同一路 `ffmpeg`；
/// - 非预热实时流在所有客户端断开后自动取消 `ffmpeg` 并清理 `.tmp`，防止快速连切歌打满 CPU；
/// - 带 `offset > 0` 的 Seek 请求走输入级 `-ss` 独立管道流，客户端断连即由 `kill_on_drop(true)` 清理且不污染缓存；
/// - 后台 `prewarm` 采用独立低优先级通道且仅在主并发槽位有空闲时启动，绝不阻塞主播放；
/// - 超出 `max_bytes` 时按文件修改时间 LRU 淘汰受控的 `s*.{ogg,mp3,m4a}` 缓存文件。
#[derive(Clone)]
pub struct StreamTranscoder {
    inner: Arc<TranscoderInner>,
}

impl StreamTranscoder {
    /// 返回转码缓存根目录路径（供设置页「存储与缓存」统计使用）。
    pub fn cache_dir(&self) -> &Path {
        &self.inner.cache_dir
    }

    /// 返回转码缓存 LRU 容量上限（字节）。
    pub fn max_cache_bytes(&self) -> u64 {
        self.inner.max_bytes
    }

    /// 根据全局配置构造转码器，并在启用时探测本机 `ffmpeg` 及可用编码器。
    ///
    /// # 参数
    /// - `settings`：全局配置
    ///
    /// # 返回值
    /// - `Self`：初始化完成的转码调度器
    pub fn from_settings(settings: &Settings) -> Self {
        let base_dir = settings.config_base_dir();
        let cache_dir = settings.stream.resolve_cache_dir(&base_dir);
        let max_concurrency = settings.stream.transcode_max_concurrency.clamp(1, 16);
        let timeout_secs = settings.stream.transcode_timeout_secs.clamp(10, 1800);
        let ffmpeg = if settings.stream.transcode_enabled {
            let (candidate, _source) = crate::domain::tools::resolve_ffmpeg_bin(settings);
            probe_ffmpeg(&candidate)
        } else {
            None
        };

        if settings.stream.transcode_enabled {
            match &ffmpeg {
                Some(bin) => {
                    tracing::info!(
                        target: "melo::stream",
                        ffmpeg = %bin.path.display(),
                        version = %bin.version_line,
                        has_libopus = bin.has_libopus,
                        has_libmp3lame = bin.has_libmp3lame,
                        cache_dir = %cache_dir.display(),
                        max_bytes = settings.stream.transcode_cache_max_bytes,
                        max_concurrency,
                        "stream_transcoder_ready"
                    );
                }
                None => {
                    tracing::info!(
                        target: "melo::stream",
                        "ffmpeg_not_found_fallback_to_original_stream"
                    );
                }
            }
        }

        Self {
            inner: Arc::new(TranscoderInner {
                transcode_enabled: settings.stream.transcode_enabled,
                ffmpeg: RwLock::new(ffmpeg),
                cache_dir,
                max_bytes: settings.stream.transcode_cache_max_bytes,
                timeout: Duration::from_secs(timeout_secs),
                semaphore: Arc::new(Semaphore::new(max_concurrency)),
                prewarm_semaphore: Arc::new(Semaphore::new(1)),
                file_in_flight: Mutex::new(HashMap::new()),
                live_in_flight: Mutex::new(HashMap::new()),
                evict_lock: tokio::sync::Mutex::new(()),
            }),
        }
    }

    /// 测试专用构造函数：显式注入 `ffmpeg` 路径（或 mock 脚本）与缓存参数。
    ///
    /// # 参数
    /// - `cache_dir`：缓存目录
    /// - `max_bytes`：LRU 字节上限
    /// - `max_concurrency`：并发转码上限
    /// - `timeout`：单曲超时时间
    /// - `ffmpeg_path`：可执行文件路径（`None` 表示模拟无 `ffmpeg` 降级）
    ///
    /// # 返回值
    /// - `Self`：测试用转码调度器
    pub fn for_test(
        cache_dir: PathBuf,
        max_bytes: u64,
        max_concurrency: usize,
        timeout: Duration,
        ffmpeg_path: Option<PathBuf>,
    ) -> Self {
        let ffmpeg = ffmpeg_path.map(|path| FfmpegBinary {
            path,
            version_line: "ffmpeg test".to_string(),
            has_libopus: true,
            has_libmp3lame: true,
        });
        Self {
            inner: Arc::new(TranscoderInner {
                transcode_enabled: true,
                ffmpeg: RwLock::new(ffmpeg),
                cache_dir,
                max_bytes,
                timeout,
                semaphore: Arc::new(Semaphore::new(max_concurrency.clamp(1, 16))),
                prewarm_semaphore: Arc::new(Semaphore::new(1)),
                file_in_flight: Mutex::new(HashMap::new()),
                live_in_flight: Mutex::new(HashMap::new()),
                evict_lock: tokio::sync::Mutex::new(()),
            }),
        }
    }

    fn current_ffmpeg(&self) -> Option<FfmpegBinary> {
        if !self.inner.transcode_enabled {
            return None;
        }
        self.inner
            .ffmpeg
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// 重新探测当前宿主/托管目录中的 `ffmpeg` 并热更新到转码调度器，无需重启服务。
    ///
    /// # 参数
    /// - `settings`：全局配置
    ///
    /// # 返回值
    /// - 无
    pub fn refresh_ffmpeg(&self, settings: &Settings) {
        let probed = if self.inner.transcode_enabled {
            let (candidate, _source) = crate::domain::tools::resolve_ffmpeg_bin(settings);
            probe_ffmpeg(&candidate)
        } else {
            None
        };
        if let Some(bin) = &probed {
            tracing::info!(
                target: "melo::stream",
                ffmpeg = %bin.path.display(),
                version = %bin.version_line,
                has_libopus = bin.has_libopus,
                has_libmp3lame = bin.has_libmp3lame,
                "stream_transcoder_ffmpeg_refreshed"
            );
        } else if self.inner.transcode_enabled {
            tracing::info!(
                target: "melo::stream",
                "stream_transcoder_ffmpeg_cleared_after_refresh"
            );
        }
        *self.inner.ffmpeg.write().unwrap_or_else(|e| e.into_inner()) = probed;
    }

    /// 返回当前服务端是否具备可用的按需转码能力。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `bool`：`transcode_enabled && ffmpeg 可执行`
    pub fn is_available(&self) -> bool {
        self.current_ffmpeg().is_some()
    }

    /// 返回探测到的 `ffmpeg` 版本首行摘要（仅用于系统状态/设置页展示）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Option<String>`：版本摘要
    pub fn ffmpeg_version(&self) -> Option<String> {
        self.inner
            .ffmpeg
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|bin| bin.version_line.clone())
    }

    /// 返回当前宿主机 `ffmpeg` 实际支持的输出流式格式列表（按推荐优先级排序）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Vec<&'static str>`：受支持格式列表
    pub fn supported_formats(&self) -> Vec<&'static str> {
        let Some(bin) = self.current_ffmpeg() else {
            return Vec::new();
        };
        let mut formats = Vec::with_capacity(3);
        if bin.has_libopus {
            formats.push(StreamFormat::Opus.as_str());
        }
        if bin.has_libmp3lame {
            formats.push(StreamFormat::Mp3.as_str());
        }
        formats.push(StreamFormat::M4a.as_str());
        formats
    }

    /// 根据宿主 `ffmpeg` 编码器能力解析最终输出格式。
    ///
    /// # 参数
    /// - `requested`：客户端请求的偏好格式
    ///
    /// # 返回值
    /// - `StreamFormat`：最终生效的格式
    pub fn select_format(&self, requested: Option<StreamFormat>) -> StreamFormat {
        let Some(bin) = self.current_ffmpeg() else {
            return requested.unwrap_or(StreamFormat::Opus);
        };
        match requested {
            Some(StreamFormat::M4a) => StreamFormat::M4a,
            Some(StreamFormat::Mp3) => {
                if bin.has_libmp3lame {
                    StreamFormat::Mp3
                } else {
                    StreamFormat::M4a
                }
            }
            Some(StreamFormat::Opus) | None => {
                if bin.has_libopus {
                    StreamFormat::Opus
                } else if bin.has_libmp3lame {
                    StreamFormat::Mp3
                } else {
                    StreamFormat::M4a
                }
            }
        }
    }

    /// 解析单曲音频流：决定直出原文件、命中磁盘缓存、开启实时边转边推或执行 Seek 管道流。
    ///
    /// # 参数
    /// - `req`：包含源路径、文件指纹、音轨元数据、目标档位、偏好格式与可选偏移的请求上下文
    ///
    /// # 返回值
    /// - `MeloResult<StreamResolution>`：最终交付策略与文件/实时字节流
    pub async fn resolve_stream(&self, req: TranscodeRequest<'_>) -> MeloResult<StreamResolution> {
        if req.quality == StreamQuality::Original {
            return Ok(StreamResolution::Original {
                mode: StreamDeliveryMode::Original,
            });
        }

        let ext = req
            .source_format
            .or_else(|| req.source_path.extension().and_then(|e| e.to_str()));
        if should_passthrough(req.quality, ext, req.source_bitrate_kbps) {
            return Ok(StreamResolution::Original {
                mode: StreamDeliveryMode::Passthrough,
            });
        }

        let Some(ffmpeg_bin) = self.current_ffmpeg() else {
            return Ok(StreamResolution::Original {
                mode: StreamDeliveryMode::FallbackOriginal,
            });
        };

        let format = self.select_format(req.format);
        let key = TranscodeKey {
            song_id: req.song_id,
            file_mtime: req.file_mtime,
            file_size: req.file_size,
            quality: req.quality,
            format,
        };
        let final_path = self.inner.cache_dir.join(key.cache_file_name());
        let seek_offset = req.offset_seconds.filter(|s| *s > 0.0);

        // 1. 无 offset 时优先直接命中已落盘完整缓存（~5ms + 完整 Range 206 + ETag）。
        if seek_offset.is_none() && is_valid_cached_file(&final_path).await {
            touch_cache_mtime(&final_path);
            return Ok(StreamResolution::Transcoded {
                cache_path: final_path,
                format,
                mode: StreamDeliveryMode::TranscodedCache,
                quality: req.quality,
            });
        }

        // 2. 带 offset > 0 的 Seek 请求：实时流式格式走输入级 `-ss` 独立管道（~50ms 起播，不写缓存）。
        if let Some(offset_secs) = seek_offset {
            if req.head_only {
                return Ok(StreamResolution::LiveHead {
                    format,
                    mode: StreamDeliveryMode::TranscodedSeek,
                    quality: req.quality,
                });
            }
            let seek_format = if format.supports_live_streaming() {
                format
            } else if ffmpeg_bin.has_libopus {
                StreamFormat::Opus
            } else if ffmpeg_bin.has_libmp3lame {
                StreamFormat::Mp3
            } else {
                // 极端环境仅支持 AAC 时回退整曲落盘文件由客户端本地 Seek。
                return self
                    .resolve_blocking_file_transcode(&ffmpeg_bin, &req, key, final_path)
                    .await;
            };
            let stream = open_seek_pipe_stream(
                Arc::clone(&self.inner),
                ffmpeg_bin.path.clone(),
                req.source_path.to_path_buf(),
                req.quality,
                seek_format,
                req.source_sample_rate,
                offset_secs,
            )
            .await?;
            return Ok(StreamResolution::LiveStream {
                stream,
                format: seek_format,
                mode: StreamDeliveryMode::TranscodedSeek,
                quality: req.quality,
                offset_seconds: Some(offset_secs),
            });
        }

        // 3. 流式格式（Opus / MP3）：未命中缓存时走实时边转边推 + 后台 Tee 原子落盘缓存。
        if format.supports_live_streaming() {
            if req.head_only {
                return Ok(StreamResolution::LiveHead {
                    format,
                    mode: StreamDeliveryMode::TranscodedLive,
                    quality: req.quality,
                });
            }
            return self
                .resolve_live_tee_stream(&ffmpeg_bin, &req, key, final_path)
                .await;
        }

        // 4. M4A（+faststart 需要整曲重写 moov 原子）：保留 singleflight 整曲落盘路径。
        self.resolve_blocking_file_transcode(&ffmpeg_bin, &req, key, final_path)
            .await
    }

    /// 触发低优先级后台预热（供前端在当前曲目稳定播放后静默预转下一首）。
    ///
    /// 预热任务共享同一 `live_in_flight` / `file_in_flight` 缓存键；若用户提前切到该曲，
    /// 主播放会直接接管正在进行的转码流。主并发槽位繁忙时温和返回 `Skipped`，绝不卡住主播放。
    ///
    /// # 参数
    /// - `req`：目标歌曲的转码请求上下文
    ///
    /// # 返回值
    /// - `MeloResult<(PrewarmStatus, StreamQuality, Option<StreamFormat>)>`：预热状态、档位与格式
    pub async fn prewarm_stream(
        &self,
        req: TranscodeRequest<'_>,
    ) -> MeloResult<(PrewarmStatus, StreamQuality, Option<StreamFormat>)> {
        if req.quality == StreamQuality::Original {
            return Ok((PrewarmStatus::Passthrough, StreamQuality::Original, None));
        }

        let ext = req
            .source_format
            .or_else(|| req.source_path.extension().and_then(|e| e.to_str()));
        if should_passthrough(req.quality, ext, req.source_bitrate_kbps) {
            return Ok((PrewarmStatus::Passthrough, StreamQuality::Original, None));
        }

        let Some(ffmpeg_bin) = self.current_ffmpeg() else {
            return Ok((PrewarmStatus::Skipped, req.quality, None));
        };

        let format = self.select_format(req.format);
        let key = TranscodeKey {
            song_id: req.song_id,
            file_mtime: req.file_mtime,
            file_size: req.file_size,
            quality: req.quality,
            format,
        };
        let final_path = self.inner.cache_dir.join(key.cache_file_name());
        if is_valid_cached_file(&final_path).await {
            touch_cache_mtime(&final_path);
            return Ok((PrewarmStatus::Ready, req.quality, Some(format)));
        }

        // 若已在主路径或预热路径进行中，直接回报 InFlight。
        if format.supports_live_streaming() {
            let already_running = self
                .inner
                .live_in_flight
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .contains_key(&key);
            if already_running {
                return Ok((PrewarmStatus::InFlight, req.quality, Some(format)));
            }
        } else {
            let already_running = self
                .inner
                .file_in_flight
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .contains_key(&key);
            if already_running {
                return Ok((PrewarmStatus::InFlight, req.quality, Some(format)));
            }
        }

        // 仅在预热通道与主并发通道均有空闲时启动，避免抢占用户切歌带宽。
        let Ok(prewarm_permit) = self.inner.prewarm_semaphore.clone().try_acquire_owned() else {
            return Ok((PrewarmStatus::Skipped, req.quality, Some(format)));
        };
        if self.inner.semaphore.available_permits() == 0 {
            drop(prewarm_permit);
            return Ok((PrewarmStatus::Skipped, req.quality, Some(format)));
        }

        if format.supports_live_streaming() {
            let (session, guard) = self
                .get_or_spawn_live_session(
                    ffmpeg_bin.path.clone(),
                    req.source_path.to_path_buf(),
                    key,
                    final_path,
                    req.source_sample_rate,
                )
                .await?;
            // 后台持有 guard 与 prewarm_permit 直到本次转码结束，期间用户切歌可直接复用同一会话。
            tokio::spawn(async move {
                let _prewarm_permit = prewarm_permit;
                let _guard = guard;
                let mut rx = session.rx.clone();
                loop {
                    let done = matches!(
                        &*rx.borrow(),
                        LiveState::Finished { .. } | LiveState::Failed(_)
                    );
                    if done || rx.changed().await.is_err() {
                        break;
                    }
                }
            });
            Ok((PrewarmStatus::Queued, req.quality, Some(format)))
        } else {
            let inner = Arc::clone(&self.inner);
            let ffmpeg_path = ffmpeg_bin.path.clone();
            let source_path = req.source_path.to_path_buf();
            let sample_rate = req.source_sample_rate;
            tokio::spawn(async move {
                let _prewarm_permit = prewarm_permit;
                let _ = execute_blocking_file_job(
                    inner,
                    ffmpeg_path,
                    source_path,
                    final_path,
                    key,
                    sample_rate,
                )
                .await;
            });
            Ok((PrewarmStatus::Queued, req.quality, Some(format)))
        }
    }

    /// 实时边转边推 + 后台同步 Tee 落盘缓存主路径（`Opus` / `Mp3`）。
    async fn resolve_live_tee_stream(
        &self,
        ffmpeg_bin: &FfmpegBinary,
        req: &TranscodeRequest<'_>,
        key: TranscodeKey,
        final_path: PathBuf,
    ) -> MeloResult<StreamResolution> {
        let (session, guard) = self
            .get_or_spawn_live_session(
                ffmpeg_bin.path.clone(),
                req.source_path.to_path_buf(),
                key,
                final_path,
                req.source_sample_rate,
            )
            .await?;

        // 等待首块音频数据就绪（实测 30–50ms）：
        // - 若 ffmpeg 立刻报错，在发送 HTTP 200 头之前准确返回错误；
        // - 若极短音频在几十毫秒内已整曲落盘，直接升级为可 Range 的磁盘缓存响应；
        // - 正常歌曲拿到第一块 16KB 即立刻返回 LiveStream，浏览器 < 200ms 出声！
        let mut rx = session.rx.clone();
        loop {
            let state = rx.borrow().clone();
            match state {
                LiveState::Writing { bytes_written } if bytes_written > 0 => {
                    let reader = open_live_session_reader(session, guard).await?;
                    return Ok(StreamResolution::LiveStream {
                        stream: reader,
                        format: key.format,
                        mode: StreamDeliveryMode::TranscodedLive,
                        quality: key.quality,
                        offset_seconds: None,
                    });
                }
                LiveState::Finished { final_path, .. } => {
                    drop(guard);
                    touch_cache_mtime(&final_path);
                    return Ok(StreamResolution::Transcoded {
                        cache_path: final_path,
                        format: key.format,
                        mode: StreamDeliveryMode::Transcoded,
                        quality: key.quality,
                    });
                }
                LiveState::Failed(err) => {
                    drop(guard);
                    return Err(MeloError::Message(err));
                }
                LiveState::Writing { .. } => {
                    if rx.changed().await.is_err() {
                        drop(guard);
                        return Err(MeloError::Message("stream_transcode_aborted".to_string()));
                    }
                }
            }
        }
    }

    /// 获取或创建同一缓存键的实时转码共享会话，并同步返回一个读者引用守卫。
    async fn get_or_spawn_live_session(
        &self,
        ffmpeg_path: PathBuf,
        source_path: PathBuf,
        key: TranscodeKey,
        final_path: PathBuf,
        sample_rate: Option<u32>,
    ) -> MeloResult<(LiveSession, LiveReaderGuard)> {
        // 先检查是否已有活跃的同键实时会话。
        {
            let guard_map = self
                .inner
                .live_in_flight
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some(existing) = guard_map.get(&key) {
                existing.active_readers.fetch_add(1, Ordering::AcqRel);
                let reader_guard = LiveReaderGuard {
                    active_readers: Arc::clone(&existing.active_readers),
                    cancel_notify: Arc::clone(&existing.cancel_notify),
                };
                return Ok((existing.clone(), reader_guard));
            }
        }

        tokio::fs::create_dir_all(&self.inner.cache_dir)
            .await
            .map_err(|err| {
                MeloError::Message(format!("stream_transcode_cache_dir_failed:{err}"))
            })?;

        let tmp_path = self.inner.cache_dir.join(format!(
            ".tmp-{}.{}",
            Uuid::new_v4(),
            key.format.extension()
        ));
        // 预先创建空临时文件，保证并发订阅者在 `live_in_flight` 中见到它时文件立即可打开。
        let mut tmp_writer = Some(
            tokio::fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&tmp_path)
                .await
                .map_err(|err| {
                    MeloError::Message(format!("stream_transcode_tmp_create_failed:{err}"))
                })?,
        );

        // 二次检查并发竞态：若创建临时文件期间已有同伴抢先登记，直接复用同伴会话。
        let (session, reader_guard, spawned_writer) = {
            let mut map = self
                .inner
                .live_in_flight
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some(existing) = map.get(&key) {
                existing.active_readers.fetch_add(1, Ordering::AcqRel);
                let reader_guard = LiveReaderGuard {
                    active_readers: Arc::clone(&existing.active_readers),
                    cancel_notify: Arc::clone(&existing.cancel_notify),
                };
                (existing.clone(), reader_guard, None)
            } else {
                let (tx, rx) = watch::channel(LiveState::Writing { bytes_written: 0 });
                let active_readers = Arc::new(AtomicUsize::new(1));
                let cancel_notify = Arc::new(Notify::new());
                let session = LiveSession {
                    tmp_path: tmp_path.clone(),
                    final_path: final_path.clone(),
                    rx,
                    active_readers: Arc::clone(&active_readers),
                    cancel_notify: Arc::clone(&cancel_notify),
                };
                map.insert(key, session.clone());
                let reader_guard = LiveReaderGuard {
                    active_readers,
                    cancel_notify,
                };
                (
                    session,
                    reader_guard,
                    Some((tx, tmp_writer.take().unwrap())),
                )
            }
        };

        if let Some((tx, writer)) = spawned_writer {
            let inner = Arc::clone(&self.inner);
            let session_bg = session.clone();
            tokio::spawn(async move {
                execute_live_tee_job(
                    inner,
                    ffmpeg_path,
                    source_path,
                    session_bg,
                    writer,
                    tx,
                    key,
                    sample_rate,
                )
                .await;
            });
        } else {
            drop(tmp_writer);
            let _ = tokio::fs::remove_file(&tmp_path).await;
        }

        Ok((session, reader_guard))
    }

    /// 整曲落盘路径（保留给需要 `+faststart` 重写头的 `M4a` 格式）。
    async fn resolve_blocking_file_transcode(
        &self,
        ffmpeg_bin: &FfmpegBinary,
        req: &TranscodeRequest<'_>,
        key: TranscodeKey,
        final_path: PathBuf,
    ) -> MeloResult<StreamResolution> {
        let (is_leader, mut rx) = {
            let mut guard = self
                .inner
                .file_in_flight
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some(existing) = guard.get(&key) {
                (false, existing.clone())
            } else {
                let (tx, rx) = watch::channel(None);
                guard.insert(key, rx.clone());
                let inner = Arc::clone(&self.inner);
                let ffmpeg_path = ffmpeg_bin.path.clone();
                let source_path = req.source_path.to_path_buf();
                let target_path = final_path.clone();
                let sample_rate = req.source_sample_rate;
                tokio::spawn(async move {
                    let result = execute_blocking_file_job(
                        Arc::clone(&inner),
                        ffmpeg_path,
                        source_path,
                        target_path,
                        key,
                        sample_rate,
                    )
                    .await;
                    let _ = tx.send(Some(result));
                    if let Ok(mut map) = inner.file_in_flight.lock() {
                        map.remove(&key);
                    }
                });
                (true, rx)
            }
        };

        let outcome = loop {
            if let Some(res) = rx.borrow().clone() {
                break res;
            }
            if rx.changed().await.is_err() {
                break Err("stream_transcode_aborted".to_string());
            }
        };

        let cache_path = outcome.map_err(MeloError::Message)?;
        Ok(StreamResolution::Transcoded {
            cache_path,
            format: key.format,
            mode: if is_leader {
                StreamDeliveryMode::Transcoded
            } else {
                StreamDeliveryMode::TranscodedCache
            },
            quality: req.quality,
        })
    }
}
