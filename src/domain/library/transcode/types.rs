//! 按需转码与实时流媒体领域模型、枚举参数与直通判定规则。

use std::path::{Path, PathBuf};
use std::pin::Pin;

use axum::body::Bytes;
use futures_util::Stream;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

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
