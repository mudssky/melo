use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use axum::body::Bytes;
use futures_util::Stream;
use futures_util::stream;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::sync::{Notify, Semaphore, watch};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::core::config::settings::Settings;
use crate::core::error::{MeloError, MeloResult};

#[cfg(test)]
mod tests;

/// 实时流式块读取尺寸（16 KiB，兼顾极低首字节延迟与系统调用效率）。
const LIVE_CHUNK_BYTES: usize = 16 * 1024;

/// 流式响应字节流类型别名。
pub type AudioByteStream =
    Pin<Box<dyn Stream<Item = Result<Bytes, std::io::Error>> + Send + 'static>>;

/// 流媒体音质档位（对应 `/api/library/songs/{id}/stream?quality=`）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum StreamQuality {
    /// 原文件无损直出（桌面端默认，也是不带 `?quality=` 时的向后兼容默认值）。
    #[default]
    Original,
    /// 高码率有损（Opus 256k / MP3·AAC 320k）。
    High,
    /// 均衡省流（Opus 160k / MP3·AAC 192k，Web 端默认）。
    Balanced,
    /// 极限省流（Opus 96k / MP3·AAC 128k，弱网移动场景）。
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

    /// 返回按传统有损（MP3/AAC）标尺衡量的目标码率（kbps）；`Original` 返回 `None`。
    ///
    /// 主要用于智能直通判定（防止把低码率 MP3/AAC 二次有损转码）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Option<u32>`：参考码率（kbps）
    pub fn target_bitrate_kbps(self) -> Option<u32> {
        match self {
            Self::Original => None,
            Self::High => Some(320),
            Self::Balanced => Some(192),
            Self::Saver => Some(128),
        }
    }
}

/// 按需转码输出编码封装格式（对应 `/api/library/songs/{id}/stream?format=`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum StreamFormat {
    /// Ogg/Opus（`libopus`）：编码速度最快、同码率音质最佳、天然支持实时流式起播。
    Opus,
    /// MP3（`libmp3lame`）：全平台浏览器零兼容顾虑、天然无头帧流式起播。
    Mp3,
    /// AAC-in-M4A（`aac + faststart`）：兼容传统 Apple/M4A 场景（整曲落盘）。
    M4a,
}

impl StreamFormat {
    /// 解析可选格式查询参数；缺省返回 `Ok(None)`，由服务端按宿主编码器能力择优。
    ///
    /// # 参数
    /// - `raw`：查询参数中的 `format` 字符串
    ///
    /// # 返回值
    /// - `Ok(Option<StreamFormat>)`：解析结果
    /// - `Err(&'static str)`：非法格式错误码
    pub fn parse_optional(raw: Option<&str>) -> Result<Option<Self>, &'static str> {
        let Some(value) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
            return Ok(None);
        };
        match value.to_ascii_lowercase().as_str() {
            "opus" | "ogg" => Ok(Some(Self::Opus)),
            "mp3" => Ok(Some(Self::Mp3)),
            "m4a" | "aac" => Ok(Some(Self::M4a)),
            _ => Err("invalid_stream_format"),
        }
    }

    /// 返回稳定格式标识。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `&'static str`：格式名
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Opus => "opus",
            Self::Mp3 => "mp3",
            Self::M4a => "m4a",
        }
    }

    /// 返回磁盘缓存文件扩展名。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `&'static str`：扩展名（不含点）
    pub fn extension(self) -> &'static str {
        match self {
            Self::Opus => "ogg",
            Self::Mp3 => "mp3",
            Self::M4a => "m4a",
        }
    }

    /// 返回对应 HTTP `Content-Type`。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `&'static str`：MIME 类型
    pub fn content_type(self) -> &'static str {
        match self {
            Self::Opus => "audio/ogg",
            Self::Mp3 => "audio/mpeg",
            Self::M4a => "audio/mp4",
        }
    }

    /// 返回是否支持实时边转边推（stdout 管道流）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `bool`：`Opus` / `Mp3` 为 `true`，`M4a` 为 `false`
    pub fn supports_live_streaming(self) -> bool {
        matches!(self, Self::Opus | Self::Mp3)
    }

    /// 根据音质档位返回该编码器实际目标码率（kbps）。
    ///
    /// Opus 压缩效率显著高于 MP3/AAC（160k Opus 约等价 256k AAC/MP3），因此按等效听感映射码率。
    ///
    /// # 参数
    /// - `quality`：音质档位
    ///
    /// # 返回值
    /// - `Option<u32>`：实际编码码率（kbps）
    pub fn bitrate_kbps(self, quality: StreamQuality) -> Option<u32> {
        match (self, quality) {
            (_, StreamQuality::Original) => None,
            (Self::Opus, StreamQuality::Saver) => Some(96),
            (Self::Opus, StreamQuality::Balanced) => Some(160),
            (Self::Opus, StreamQuality::High) => Some(256),
            (Self::Mp3 | Self::M4a, StreamQuality::Saver) => Some(128),
            (Self::Mp3 | Self::M4a, StreamQuality::Balanced) => Some(192),
            (Self::Mp3 | Self::M4a, StreamQuality::High) => Some(320),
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
    /// 本次实时由 `ffmpeg` 整曲转码并原子落盘后交付（主要用于 `m4a` 或超短曲目）。
    Transcoded,
    /// 本次实时由 `ffmpeg` 边转边推给浏览器，同时在后台 Tee 落盘缓存（低延迟主力）。
    TranscodedLive,
    /// 带 `offset > 0` 的实时 Seek 管道流（不写盘、客户端断开即停）。
    TranscodedSeek,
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
            Self::TranscodedLive => "transcoded-live",
            Self::TranscodedSeek => "transcoded-seek",
            Self::TranscodedCache => "transcoded-cache",
            Self::FallbackOriginal => "fallback-original",
        }
    }
}

/// 后台预热接口状态枚举。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PrewarmStatus {
    /// 磁盘缓存已就绪，下次播放将直接命中缓存。
    Ready,
    /// 该曲目本身走原文件或智能直通，无需转码预热。
    Passthrough,
    /// 已排入后台低优先级预热任务。
    Queued,
    /// 同键转码已在运行中，无需重复触发。
    InFlight,
    /// 服务端不可转码或当前并发繁忙，已温和跳过本次预热（绝不阻塞主播放）。
    Skipped,
}

/// 转码缓存键：源文件任一尺寸、修改时间、音质档位或输出格式变更均自动隔离失效。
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
    /// 输出流式编码格式。
    pub format: StreamFormat,
}

impl TranscodeKey {
    /// 生成受控的缓存文件名（`s<id>-<mtime>-<size>-<profile>.<ext>`）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `String`：缓存文件名
    pub fn cache_file_name(self) -> String {
        format!(
            "s{}-{}-{}-{}.{}",
            self.song_id,
            self.file_mtime,
            self.file_size,
            self.quality.as_str(),
            self.format.extension()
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
    /// 客户端偏好的输出格式（`None` 时由服务端按能力自动择优）。
    pub format: Option<StreamFormat>,
    /// 可选起播时间偏移（秒）；`> 0` 时走实时 Seek 管道流。
    pub offset_seconds: Option<f64>,
    /// 是否仅探测元信息（`HEAD` 请求不主动拉起实时转码）。
    pub head_only: bool,
}

/// 流解析结果：支持原文件直出、已落盘缓存文件、实时边转边推流与 `HEAD` 占位响应。
pub enum StreamResolution {
    /// 直出原文件（原音质 / 智能直通 / 无 `ffmpeg` 优雅降级）。
    Original {
        /// 实际交付模式。
        mode: StreamDeliveryMode,
    },
    /// 服务已落盘的完整转码缓存文件（支持精确 `Content-Length`、`ETag` 与 HTTP `Range 206`）。
    Transcoded {
        /// 落盘缓存文件绝对路径。
        cache_path: PathBuf,
        /// 输出格式。
        format: StreamFormat,
        /// 实际交付模式（`Transcoded` 或 `TranscodedCache`）。
        mode: StreamDeliveryMode,
        /// 生效的目标档位。
        quality: StreamQuality,
    },
    /// 实时流式响应体（边转边推或 `offset > 0` Seek 管道），客户端首字节延迟 < 100ms。
    LiveStream {
        /// 异步字节流。
        stream: AudioByteStream,
        /// 输出格式。
        format: StreamFormat,
        /// 实际交付模式（`TranscodedLive` 或 `TranscodedSeek`）。
        mode: StreamDeliveryMode,
        /// 生效的目标档位。
        quality: StreamQuality,
        /// 生效的起播时间偏移（秒）。
        offset_seconds: Option<f64>,
    },
    /// `HEAD` 请求遇到未缓存实时流时的轻量占位（不阻塞执行整曲转码）。
    LiveHead {
        /// 输出格式。
        format: StreamFormat,
        /// 实际交付模式。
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
    has_libopus: bool,
    has_libmp3lame: bool,
}

/// 整曲落盘（M4A）singleflight 状态。
type FileInFlightResult = Result<PathBuf, String>;
type FileInFlightMap = HashMap<TranscodeKey, watch::Receiver<Option<FileInFlightResult>>>;

/// 实时边转边推（Opus / MP3）进度状态机。
#[derive(Debug, Clone)]
enum LiveState {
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
struct LiveSession {
    tmp_path: PathBuf,
    final_path: PathBuf,
    rx: watch::Receiver<LiveState>,
    active_readers: Arc<AtomicUsize>,
    cancel_notify: Arc<Notify>,
}

type LiveInFlightMap = HashMap<TranscodeKey, LiveSession>;

/// 实时流读者引用计数守卫：离开作用域时自动递减计数，并在归零时通知后台取消 `ffmpeg`。
struct LiveReaderGuard {
    active_readers: Arc<AtomicUsize>,
    cancel_notify: Arc<Notify>,
}

impl Drop for LiveReaderGuard {
    fn drop(&mut self) {
        if self.active_readers.fetch_sub(1, Ordering::AcqRel) == 1 {
            self.cancel_notify.notify_waiters();
        }
    }
}

struct TranscoderInner {
    transcode_enabled: bool,
    ffmpeg: Option<FfmpegBinary>,
    cache_dir: PathBuf,
    max_bytes: u64,
    timeout: Duration,
    semaphore: Arc<Semaphore>,
    prewarm_semaphore: Arc<Semaphore>,
    file_in_flight: Mutex<FileInFlightMap>,
    live_in_flight: Mutex<LiveInFlightMap>,
    evict_lock: tokio::sync::Mutex<()>,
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
                ffmpeg,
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
                ffmpeg,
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

    /// 返回当前宿主机 `ffmpeg` 实际支持的输出流式格式列表（按推荐优先级排序）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Vec<&'static str>`：受支持格式列表
    pub fn supported_formats(&self) -> Vec<&'static str> {
        let Some(bin) = self
            .inner
            .ffmpeg
            .as_ref()
            .filter(|_| self.inner.transcode_enabled)
        else {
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
        let Some(bin) = self.inner.ffmpeg.as_ref() else {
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
                    .resolve_blocking_file_transcode(ffmpeg_bin, &req, key, final_path)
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
                .resolve_live_tee_stream(ffmpeg_bin, &req, key, final_path)
                .await;
        }

        // 4. M4A（+faststart 需要整曲重写 moov 原子）：保留 singleflight 整曲落盘路径。
        self.resolve_blocking_file_transcode(ffmpeg_bin, &req, key, final_path)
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

        let Some(ffmpeg_bin) = self
            .inner
            .ffmpeg
            .as_ref()
            .filter(|_| self.inner.transcode_enabled)
        else {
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

/// 后台运行 `ffmpeg ... pipe:1`，将音频流实时刷入页缓存临时文件并通知全部订阅者，结束后原子落盘缓存。
#[allow(clippy::too_many_arguments)]
async fn execute_live_tee_job(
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
async fn open_live_session_reader(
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
async fn open_seek_pipe_stream(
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

/// 构造流式转码 `ffmpeg` 命令（输出到 `pipe:1`）。
fn build_streaming_ffmpeg_command(
    ffmpeg_path: &Path,
    source_path: &Path,
    bitrate_kbps: u32,
    format: StreamFormat,
    source_sample_rate: Option<u32>,
    offset_seconds: Option<f64>,
) -> tokio::process::Command {
    let mut cmd = tokio::process::Command::new(ffmpeg_path);
    cmd.kill_on_drop(true)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .arg("-nostdin")
        .arg("-hide_banner")
        .arg("-loglevel")
        .arg("error");

    // 输入级 `-ss`：直接跳到目标时间帧附近，避免从 0 秒解码丢弃。
    if let Some(offset) = offset_seconds.filter(|s| *s > 0.0) {
        cmd.arg("-ss").arg(format!("{offset:.3}"));
    }

    cmd.arg("-i")
        .arg(source_path)
        .arg("-vn")
        .arg("-sn")
        .arg("-dn")
        .arg("-map")
        .arg("0:a:0");

    match format {
        StreamFormat::Opus => {
            cmd.arg("-c:a")
                .arg("libopus")
                .arg("-b:a")
                .arg(format!("{bitrate_kbps}k"))
                .arg("-vbr")
                .arg("on")
                .arg("-ar")
                .arg("48000")
                .arg("-ac")
                .arg("2")
                .arg("-f")
                .arg("ogg")
                .arg("pipe:1");
        }
        StreamFormat::Mp3 => {
            cmd.arg("-c:a")
                .arg("libmp3lame")
                .arg("-b:a")
                .arg(format!("{bitrate_kbps}k"));
            if source_sample_rate.is_some_and(|sr| sr > 48_000) {
                cmd.arg("-ar").arg("48000");
            }
            cmd.arg("-f").arg("mp3").arg("pipe:1");
        }
        StreamFormat::M4a => {
            cmd.arg("-c:a")
                .arg("aac")
                .arg("-b:a")
                .arg(format!("{bitrate_kbps}k"));
            if source_sample_rate.is_some_and(|sr| sr > 48_000) {
                cmd.arg("-ar").arg("48000");
            }
            cmd.arg("-movflags")
                .arg("+frag_keyframe+empty_moov+default_base_moof")
                .arg("-f")
                .arg("mp4")
                .arg("pipe:1");
        }
    }

    cmd
}

/// 在独立后台任务内获取全局并发许可、执行整曲 `ffmpeg` 原子落盘并触发 LRU 淘汰（用于 M4A）。
async fn execute_blocking_file_job(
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

/// 调用外部 `ffmpeg` 子进程将音频转码为 AAC-in-M4A（`+faststart`）临时文件。
async fn run_ffmpeg_to_m4a_file(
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

/// 轻量探测外部 `ffmpeg` 是否可执行、提取版本首行并检测 `libopus` / `libmp3lame` 编码器。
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
    let short_version = first_line
        .split(" Copyright")
        .next()
        .unwrap_or(&first_line)
        .trim()
        .to_string();

    let (has_libopus, has_libmp3lame) = probe_ffmpeg_encoders(candidate);
    Some(FfmpegBinary {
        path: candidate.to_path_buf(),
        version_line: short_version,
        has_libopus,
        has_libmp3lame,
    })
}

/// 探测 `ffmpeg -encoders` 中是否编入 `libopus` 与 `libmp3lame`。
fn probe_ffmpeg_encoders(candidate: &Path) -> (bool, bool) {
    let Ok(output) = std::process::Command::new(candidate)
        .args(["-hide_banner", "-encoders"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .output()
    else {
        return (false, false);
    };
    if !output.status.success() {
        return (false, false);
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut has_opus = false;
    let mut has_mp3 = false;
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let Some(flags) = parts.next() else {
            continue;
        };
        let Some(name) = parts.next() else {
            continue;
        };
        if !flags.starts_with('A') {
            continue;
        }
        if name == "libopus" {
            has_opus = true;
        } else if name == "libmp3lame" {
            has_mp3 = true;
        }
    }
    (has_opus, has_mp3)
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

/// 判断文件名是否属于本引擎管理的受控转码缓存文件（支持 `.ogg`/`.mp3`/`.m4a`，防止误删无关文件）。
fn is_managed_cache_file(file_name: &str) -> bool {
    let Some(rest) = file_name.strip_prefix('s') else {
        return false;
    };
    let Some(stem) = rest
        .strip_suffix(".ogg")
        .or_else(|| rest.strip_suffix(".mp3"))
        .or_else(|| rest.strip_suffix(".m4a"))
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
