use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use tokio::sync::{Semaphore, watch};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::core::config::settings::Settings;
use crate::core::error::{MeloError, MeloResult};

#[cfg(test)]
mod tests;

/// 流媒体音质档位（对应 `/api/library/songs/{id}/stream?quality=`）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum StreamQuality {
    /// 原文件无损直出（桌面端默认，也是不带 `?quality=` 时的向后兼容默认值）。
    #[default]
    Original,
    /// 高码率有损（320 kbps AAC in M4A）。
    High,
    /// 均衡省流（192 kbps AAC in M4A，Web 端默认）。
    Balanced,
    /// 极限省流（128 kbps AAC in M4A，弱网移动场景）。
    Saver,
}

impl StreamQuality {
    /// 解析可选的查询参数字符串；缺省或空白默认返回 `Original` 保持向后兼容。
    ///
    /// # 参数
    /// - `raw`：查询参数中的 `quality` 字符串
    ///
    /// # 返回值
    /// - `Ok(StreamQuality)`：合法音质档位
    /// - `Err(&'static str)`：非法档位错误码
    pub fn parse_optional(raw: Option<&str>) -> Result<Self, &'static str> {
        let Some(value) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
            return Ok(Self::Original);
        };
        match value.to_ascii_lowercase().as_str() {
            "original" => Ok(Self::Original),
            "high" => Ok(Self::High),
            "balanced" => Ok(Self::Balanced),
            "saver" => Ok(Self::Saver),
            _ => Err("invalid_stream_quality"),
        }
    }

    /// 返回稳定小写档位名。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `&'static str`：档位标识
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::High => "high",
            Self::Balanced => "balanced",
            Self::Saver => "saver",
        }
    }

    /// 返回目标转码码率（kbps）；`Original` 返回 `None`。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Option<u32>`：目标码率（kbps）
    pub fn target_bitrate_kbps(self) -> Option<u32> {
        match self {
            Self::Original => None,
            Self::High => Some(320),
            Self::Balanced => Some(192),
            Self::Saver => Some(128),
        }
    }
}

/// 音频流实际交付模式（通过 `X-Melo-Stream-Mode` 暴露给客户端与运维排查）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamDeliveryMode {
    /// 客户端请求原文件直出。
    Original,
    /// 源已是浏览器原生支持的低/同码率有损格式，智能直通避免二次有损劣化。
    Passthrough,
    /// 本次实时由 `ffmpeg` 按需转码并原子落盘后交付。
    Transcoded,
    /// 直接命中磁盘转码缓存（或合并到同键并发转码结果）。
    TranscodedCache,
    /// 服务端未检测到 `ffmpeg` 或禁用转码，自动降级为原文件直出。
    FallbackOriginal,
}

impl StreamDeliveryMode {
    /// 返回稳定响应头取值。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `&'static str`：模式字符串
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Passthrough => "passthrough",
            Self::Transcoded => "transcoded",
            Self::TranscodedCache => "transcoded-cache",
            Self::FallbackOriginal => "fallback-original",
        }
    }
}

/// 转码缓存键：源文件任一尺寸或修改时间变更均自动失效。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TranscodeKey {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 源文件修改时间戳（秒）。
    pub file_mtime: u64,
    /// 源文件字节大小。
    pub file_size: u64,
    /// 目标音质档位。
    pub quality: StreamQuality,
}

impl TranscodeKey {
    /// 生成受控的缓存文件名（`s<id>-<mtime>-<size>-<profile>.m4a`）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `String`：缓存文件名
    pub fn cache_file_name(self) -> String {
        format!(
            "s{}-{}-{}-{}.m4a",
            self.song_id,
            self.file_mtime,
            self.file_size,
            self.quality.as_str()
        )
    }
}

/// 按需转码解析请求上下文。
#[derive(Debug, Clone)]
pub struct TranscodeRequest<'a> {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 经安全路径校验的源音频绝对路径。
    pub source_path: &'a Path,
    /// 源文件字节大小。
    pub file_size: u64,
    /// 源文件修改时间戳（秒）。
    pub file_mtime: u64,
    /// 源格式/扩展名（优先来自数据库元数据，缺省时从文件名提取）。
    pub source_format: Option<&'a str>,
    /// 源音频码率（kbps）。
    pub source_bitrate_kbps: Option<u32>,
    /// 源音频采样率（Hz）。
    pub source_sample_rate: Option<u32>,
    /// 客户端请求的目标音质档位。
    pub quality: StreamQuality,
}

/// 流解析结果：指示直接服务原文件，或服务已落盘的转码缓存文件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamResolution {
    /// 直出原文件（原音质 / 智能直通 / 无 `ffmpeg` 优雅降级）。
    Original {
        /// 实际交付模式。
        mode: StreamDeliveryMode,
    },
    /// 服务已落盘的 AAC-in-M4A 转码缓存文件。
    Transcoded {
        /// 落盘缓存文件绝对路径。
        cache_path: PathBuf,
        /// 实际交付模式（`Transcoded` 或 `TranscodedCache`）。
        mode: StreamDeliveryMode,
        /// 生效的目标档位。
        quality: StreamQuality,
    },
}

/// 判断源文件在请求目标档位时是否应直接透传原文件，避免二次有损劣化。
///
/// 规则：
/// - `Original` 档位始终直出原文件；
/// - 浏览器原生兼容的有损格式（`mp3` / `m4a` / `aac` / `ogg` / `oga` / `opus` / `webm`）
///   且源码率已知并 `<= target_kbps` 时直接透传（防止把高码率 ALAC `.m4a` 误直通）；
/// - 无损或冷门格式（`flac` / `wav` / `aiff` / `ape` / `wv` / `dsf` / `tak` 等）走按需转码。
///
/// # 参数
/// - `quality`：目标音质档位
/// - `source_ext`：源格式/扩展名（大小写不敏感）
/// - `source_bitrate_kbps`：源音频码率（kbps）
///
/// # 返回值
/// - `bool`：`true` 表示智能直通原文件，`false` 表示需要转码
pub fn should_passthrough(
    quality: StreamQuality,
    source_ext: Option<&str>,
    source_bitrate_kbps: Option<u32>,
) -> bool {
    let Some(target_kbps) = quality.target_bitrate_kbps() else {
        return true;
    };
    let Some(ext) = source_ext
        .map(|s| s.trim().trim_start_matches('.').to_ascii_lowercase())
        .filter(|s| !s.is_empty())
    else {
        return false;
    };
    let browser_native_lossy = matches!(
        ext.as_str(),
        "mp3" | "m4a" | "aac" | "ogg" | "oga" | "opus" | "webm"
    );
    if !browser_native_lossy {
        return false;
    }
    matches!(source_bitrate_kbps, Some(bps) if bps > 0 && bps <= target_kbps)
}

/// 探测到的外部 `ffmpeg` 可执行能力信息。
#[derive(Debug, Clone)]
struct FfmpegBinary {
    path: PathBuf,
    version_line: String,
}

type InFlightResult = Result<PathBuf, String>;
type InFlightMap = HashMap<TranscodeKey, watch::Receiver<Option<InFlightResult>>>;

struct TranscoderInner {
    transcode_enabled: bool,
    ffmpeg: Option<FfmpegBinary>,
    cache_dir: PathBuf,
    max_bytes: u64,
    timeout: Duration,
    semaphore: Arc<Semaphore>,
    in_flight: Mutex<InFlightMap>,
    evict_lock: tokio::sync::Mutex<()>,
}

/// 服务端按需音频转码与 LRU 磁盘缓存调度器。
///
/// 具备以下并发与容错约束：
/// - 同 `(song_id, file_mtime, file_size, quality)` 并发请求走 singleflight 合并，仅触发一次 `ffmpeg`；
/// - 转码子进程在独立后台任务中运行，避免浏览器 Range 探测断连打断正在进行的转码；
/// - 临时文件写入成功后原子 `rename` 落盘，超时或失败自动清理临时文件与子进程；
/// - 超出 `max_bytes` 时按文件修改时间 LRU 淘汰受控的 `s*.m4a` 缓存文件。
#[derive(Clone)]
pub struct StreamTranscoder {
    inner: Arc<TranscoderInner>,
}

impl StreamTranscoder {
    /// 根据全局配置构造转码器，并在启用时探测本机 `ffmpeg`。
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
            let candidate = settings
                .stream
                .ffmpeg_path
                .as_ref()
                .map(|p| p.as_std_path().to_path_buf())
                .unwrap_or_else(|| PathBuf::from("ffmpeg"));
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
                ffmpeg,
                cache_dir,
                max_bytes: settings.stream.transcode_cache_max_bytes,
                timeout: Duration::from_secs(timeout_secs),
                semaphore: Arc::new(Semaphore::new(max_concurrency)),
                in_flight: Mutex::new(HashMap::new()),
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
        });
        Self {
            inner: Arc::new(TranscoderInner {
                transcode_enabled: true,
                ffmpeg,
                cache_dir,
                max_bytes,
                timeout,
                semaphore: Arc::new(Semaphore::new(max_concurrency.clamp(1, 16))),
                in_flight: Mutex::new(HashMap::new()),
                evict_lock: tokio::sync::Mutex::new(()),
            }),
        }
    }

    /// 返回当前服务端是否具备可用的按需转码能力。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `bool`：`transcode_enabled && ffmpeg 可执行`
    pub fn is_available(&self) -> bool {
        self.inner.transcode_enabled && self.inner.ffmpeg.is_some()
    }

    /// 返回探测到的 `ffmpeg` 版本首行摘要（仅用于系统状态/设置页展示）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Option<&str>`：版本摘要
    pub fn ffmpeg_version(&self) -> Option<&str> {
        self.inner
            .ffmpeg
            .as_ref()
            .map(|bin| bin.version_line.as_str())
    }

    /// 解析单曲音频流：决定直出原文件、命中磁盘缓存或执行去重按需转码。
    ///
    /// # 参数
    /// - `req`：包含源路径、文件指纹、音轨元数据与目标档位的请求上下文
    ///
    /// # 返回值
    /// - `MeloResult<StreamResolution>`：最终交付策略与文件路径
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

        let Some(ffmpeg_bin) = self
            .inner
            .ffmpeg
            .as_ref()
            .filter(|_| self.inner.transcode_enabled)
        else {
            return Ok(StreamResolution::Original {
                mode: StreamDeliveryMode::FallbackOriginal,
            });
        };

        let key = TranscodeKey {
            song_id: req.song_id,
            file_mtime: req.file_mtime,
            file_size: req.file_size,
            quality: req.quality,
        };
        let final_path = self.inner.cache_dir.join(key.cache_file_name());

        if is_valid_cached_file(&final_path).await {
            touch_cache_mtime(&final_path);
            return Ok(StreamResolution::Transcoded {
                cache_path: final_path,
                mode: StreamDeliveryMode::TranscodedCache,
                quality: req.quality,
            });
        }

        // Singleflight：同键并发请求共享同一个 watch 通道，只拉起一次后台转码任务。
        let (is_leader, mut rx) = {
            let mut guard = self
                .inner
                .in_flight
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
                    let result = execute_transcode_job(
                        Arc::clone(&inner),
                        ffmpeg_path,
                        source_path,
                        target_path,
                        key,
                        sample_rate,
                    )
                    .await;
                    let _ = tx.send(Some(result));
                    if let Ok(mut map) = inner.in_flight.lock() {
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
            mode: if is_leader {
                StreamDeliveryMode::Transcoded
            } else {
                StreamDeliveryMode::TranscodedCache
            },
            quality: req.quality,
        })
    }
}

/// 在独立后台任务内获取全局并发许可、执行 `ffmpeg` 原子落盘并触发 LRU 淘汰。
async fn execute_transcode_job(
    inner: Arc<TranscoderInner>,
    ffmpeg_path: PathBuf,
    source_path: PathBuf,
    final_path: PathBuf,
    key: TranscodeKey,
    source_sample_rate: Option<u32>,
) -> InFlightResult {
    let _permit = inner
        .semaphore
        .clone()
        .acquire_owned()
        .await
        .map_err(|_| "stream_transcode_semaphore_closed".to_string())?;

    // 二次检查：等待信号量期间若已有缓存文件落盘则直接复用。
    if is_valid_cached_file(&final_path).await {
        touch_cache_mtime(&final_path);
        return Ok(final_path);
    }

    tokio::fs::create_dir_all(&inner.cache_dir)
        .await
        .map_err(|err| format!("stream_transcode_cache_dir_failed:{err}"))?;

    let tmp_path = inner.cache_dir.join(format!(".tmp-{}.m4a", Uuid::new_v4()));
    let bitrate_kbps = key.quality.target_bitrate_kbps().unwrap_or(192);

    let run = run_ffmpeg_to_file(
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
        // 并发竞态下若目标已被其他路径原子写入，仍视为成功。
        if is_valid_cached_file(&final_path).await {
            return Ok(final_path);
        }
        return Err(format!("stream_transcode_rename_failed:{err}"));
    }

    evict_lru_if_needed(&inner, &final_path).await;
    Ok(final_path)
}

/// 调用外部 `ffmpeg` 子进程将音频转码为 AAC-in-M4A（`+faststart`）临时文件。
async fn run_ffmpeg_to_file(
    ffmpeg_path: &Path,
    source_path: &Path,
    tmp_path: &Path,
    bitrate_kbps: u32,
    source_sample_rate: Option<u32>,
    timeout: Duration,
) -> Result<(), String> {
    let mut cmd = tokio::process::Command::new(ffmpeg_path);
    cmd.kill_on_drop(true)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .arg("-nostdin")
        .arg("-hide_banner")
        .arg("-loglevel")
        .arg("error")
        .arg("-y")
        .arg("-i")
        .arg(source_path)
        .arg("-vn")
        .arg("-sn")
        .arg("-dn")
        .arg("-map")
        .arg("0:a:0")
        .arg("-c:a")
        .arg("aac")
        .arg("-b:a")
        .arg(format!("{bitrate_kbps}k"));

    // 超过 48kHz 的 Hi-Res 音频（如 96kHz/192kHz）收敛到 48kHz，保证浏览器与移动设备 AAC 兼容性。
    if source_sample_rate.is_some_and(|sr| sr > 48_000) {
        cmd.arg("-ar").arg("48000");
    }

    cmd.arg("-movflags")
        .arg("+faststart")
        .arg("-f")
        .arg("mp4")
        .arg(tmp_path);

    let output = tokio::time::timeout(timeout, cmd.output())
        .await
        .map_err(|_| format!("stream_transcode_timeout:{}s", timeout.as_secs()))?
        .map_err(|err| format!("stream_transcode_spawn_failed:{err}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.trim();
        let brief = if detail.is_empty() {
            format!("exit_status={}", output.status)
        } else {
            detail.chars().take(240).collect()
        };
        tracing::warn!(
            target: "melo::stream",
            source = %source_path.display(),
            detail = %brief,
            "ffmpeg_transcode_failed"
        );
        return Err(format!("stream_transcode_failed:{brief}"));
    }

    Ok(())
}

/// 轻量探测外部 `ffmpeg` 是否可执行并提取首行版本摘要。
fn probe_ffmpeg(candidate: &Path) -> Option<FfmpegBinary> {
    let output = std::process::Command::new(candidate)
        .arg("-version")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let first_line = stdout
        .lines()
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("ffmpeg")
        .to_string();
    // 截断版权尾注，仅保留如 "ffmpeg version 9.1"
    let short_version = first_line
        .split(" Copyright")
        .next()
        .unwrap_or(&first_line)
        .trim()
        .to_string();
    Some(FfmpegBinary {
        path: candidate.to_path_buf(),
        version_line: short_version,
    })
}

/// 检查目标缓存文件是否存在且非空。
async fn is_valid_cached_file(path: &Path) -> bool {
    tokio::fs::metadata(path)
        .await
        .is_ok_and(|meta| meta.is_file() && meta.len() > 0)
}

/// 命中缓存时尽力刷新修改时间，供 LRU 淘汰判断最近使用顺序。
fn touch_cache_mtime(path: &Path) {
    if let Ok(file) = std::fs::OpenOptions::new().write(true).open(path) {
        let _ = file.set_modified(SystemTime::now());
    }
}

/// 判断文件名是否属于本引擎管理的受控转码缓存文件（防止误删无关文件）。
fn is_managed_cache_file(file_name: &str) -> bool {
    let Some(stem) = file_name
        .strip_prefix('s')
        .and_then(|s| s.strip_suffix(".m4a"))
    else {
        return false;
    };
    let parts: Vec<&str> = stem.split('-').collect();
    if parts.len() != 4 {
        return false;
    }
    parts[0].parse::<i64>().is_ok()
        && parts[1].parse::<u64>().is_ok()
        && parts[2].parse::<u64>().is_ok()
        && matches!(parts[3], "high" | "balanced" | "saver")
}

/// 当转码缓存目录总占用超过上限时，按修改时间由旧到新淘汰受控缓存文件。
async fn evict_lru_if_needed(inner: &TranscoderInner, keep_path: &Path) {
    if inner.max_bytes == 0 {
        return;
    }
    let Ok(_guard) = inner.evict_lock.try_lock() else {
        return;
    };
    let cache_dir = inner.cache_dir.clone();
    let max_bytes = inner.max_bytes;
    let keep = keep_path.to_path_buf();
    let _ = tokio::task::spawn_blocking(move || {
        evict_lru_dir_sync(&cache_dir, max_bytes, &keep);
    })
    .await;
}

/// 同步扫描缓存目录并按 mtime 升序淘汰超限的受控缓存文件。
fn evict_lru_dir_sync(cache_dir: &Path, max_bytes: u64, keep_path: &Path) {
    let Ok(read_dir) = std::fs::read_dir(cache_dir) else {
        return;
    };
    let mut entries: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
    let mut total_bytes: u64 = 0;

    for entry in read_dir.flatten() {
        let path = entry.path();
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if !is_managed_cache_file(&name) {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let len = meta.len();
        let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        total_bytes = total_bytes.saturating_add(len);
        entries.push((path, len, modified));
    }

    if total_bytes <= max_bytes {
        return;
    }

    entries.sort_by_key(|(_, _, modified)| *modified);
    for (path, len, _) in entries {
        if total_bytes <= max_bytes {
            break;
        }
        if path == keep_path {
            continue;
        }
        if std::fs::remove_file(&path).is_ok() {
            total_bytes = total_bytes.saturating_sub(len);
        }
    }
}
