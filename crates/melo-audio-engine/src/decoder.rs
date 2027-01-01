use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use symphonia::core::audio::sample::Sample;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::{Time, TimeBase};

use crate::error::{AudioEngineError, AudioEngineResult};

/// 当前解码音频流的技术规格（供 UI 展示 Hi-Res / Exclusive 徽标与声卡配置）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "utoipa", derive(utoipa::ToSchema))]
pub struct AudioStreamSpec {
    /// 源采样率（Hz，例如 44100 / 48000 / 96000 / 192000）。
    pub sample_rate: u32,
    /// 声道数（通常为 2）。
    pub channels: u16,
    /// 源位深（如 16 / 24 / 32；有损压缩格式可能为 None）。
    pub bit_depth: Option<u32>,
    /// 解码器/格式标识（如 `flac` / `mp3` / `aac` / `alac` / `vorbis`）。
    pub codec: String,
    /// 估算总时长（秒）。
    pub duration_seconds: Option<f64>,
}

/// 基于纯 Rust `symphonia 0.6` 的流式音频解码器。
pub struct SymphoniaTrackDecoder {
    path: PathBuf,
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    time_base: Option<TimeBase>,
    spec: AudioStreamSpec,
    decoded_frames: u64,
    scratch: Vec<f32>,
}

impl SymphoniaTrackDecoder {
    /// 打开本地音频文件并初始化纯 Rust 解码器。
    ///
    /// # 参数
    /// - `path`：本地音频文件路径（支持 FLAC / M4A(AAC/ALAC) / MP3 / OGG / WAV / AIFF）
    ///
    /// # 返回值
    /// - `AudioEngineResult<Self>`：就绪的解码器实例
    pub fn open(path: &Path) -> AudioEngineResult<Self> {
        let file = File::open(path).map_err(|err| AudioEngineError::Io(err.to_string()))?;
        let ext = path.extension().and_then(|e| e.to_str());
        Self::open_media_source(Box::new(file), path.to_path_buf(), ext)
    }

    /// 从内存音频字节流初始化纯 Rust 解码器（供音频片段上传识曲等场景免落盘解码）。
    ///
    /// # 参数
    /// - `bytes`：音频文件原始字节
    /// - `ext_hint`：可选扩展名提示（如 `"wav"`、`"mp3"`、`"flac"`、`"m4a"`）
    ///
    /// # 返回值
    /// - `AudioEngineResult<Self>`：就绪的解码器实例
    pub fn open_bytes(bytes: Vec<u8>, ext_hint: Option<&str>) -> AudioEngineResult<Self> {
        let cursor = std::io::Cursor::new(bytes);
        Self::open_media_source(Box::new(cursor), PathBuf::from("<memory>"), ext_hint)
    }

    /// 基于任意 `symphonia::core::io::MediaSource`（例如 `ProgressiveFileSource`）初始化流式解码器。
    ///
    /// # 参数
    /// - `source`：可读（可 Seek）媒体源
    /// - `label`：日志/状态标识路径或 URL
    /// - `ext_hint`：可选扩展名提示（如 `"flac"`、`"mp3"`、`"m4a"`、`"ogg"`）
    ///
    /// # 返回值
    /// - `AudioEngineResult<Self>`：就绪的解码器实例
    pub fn open_media_source(
        source: Box<dyn symphonia::core::io::MediaSource>,
        label: PathBuf,
        ext_hint: Option<&str>,
    ) -> AudioEngineResult<Self> {
        let mss = MediaSourceStream::new(source, Default::default());

        let mut hint = Hint::new();
        if let Some(ext) = ext_hint.map(str::trim).filter(|e| !e.is_empty()) {
            hint.with_extension(ext);
        }

        let fmt_opts = FormatOptions::default();
        let meta_opts = MetadataOptions::default();
        let dec_opts = AudioDecoderOptions::default();

        let format = symphonia::default::get_probe()
            .probe(&hint, mss, fmt_opts, meta_opts)
            .map_err(|err| AudioEngineError::Probe(err.to_string()))?;

        let track = format
            .default_track(TrackType::Audio)
            .ok_or_else(|| AudioEngineError::Probe("no_audio_track_found".to_string()))?;

        let track_id = track.id;
        let time_base = track.time_base;
        let audio_params = track
            .codec_params
            .as_ref()
            .and_then(|params| params.audio())
            .ok_or_else(|| AudioEngineError::Probe("missing_audio_codec_params".to_string()))?
            .clone();

        let sample_rate = audio_params
            .sample_rate
            .ok_or_else(|| AudioEngineError::Probe("missing_sample_rate".to_string()))?;
        let channels = audio_params
            .channels
            .as_ref()
            .map(|ch| ch.count() as u16)
            .unwrap_or(2)
            .max(1);
        let bit_depth = audio_params.bits_per_sample;
        let duration_seconds = track.num_frames.and_then(|frames| {
            if sample_rate > 0 {
                Some(frames as f64 / f64::from(sample_rate))
            } else {
                None
            }
        });
        let codec = ext_hint
            .map(|e| e.trim().to_ascii_lowercase())
            .filter(|e| !e.is_empty())
            .unwrap_or_else(|| "audio".to_string());

        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(&audio_params, &dec_opts)
            .map_err(|err| AudioEngineError::Decode(format!("make_decoder_failed: {err}")))?;

        Ok(Self {
            path: label,
            format,
            decoder,
            track_id,
            time_base,
            spec: AudioStreamSpec {
                sample_rate,
                channels,
                bit_depth,
                codec,
                duration_seconds,
            },
            decoded_frames: 0,
            scratch: Vec::with_capacity(4096 * usize::from(channels)),
        })
    }

    /// 返回音频流规格。
    pub fn spec(&self) -> &AudioStreamSpec {
        &self.spec
    }

    /// 返回当前音频文件路径或流标识。
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 返回当前已解码位置。
    pub fn current_position(&self) -> Duration {
        if self.spec.sample_rate == 0 {
            return Duration::ZERO;
        }
        Duration::from_secs_f64(self.decoded_frames as f64 / f64::from(self.spec.sample_rate))
    }

    /// 解码下一个音频帧包，输出交错排列的 `f32` PCM 样本（范围 `-1.0..=1.0`）。
    ///
    /// 返回 `Ok(None)` 表示自然到达文件末尾（EOF）。
    pub fn next_pcm_packet(&mut self) -> AudioEngineResult<Option<&[f32]>> {
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(packet)) => packet,
                Ok(None) => return Ok(None),
                Err(SymphoniaError::IoError(err))
                    if err.kind() == std::io::ErrorKind::UnexpectedEof =>
                {
                    return Ok(None);
                }
                Err(SymphoniaError::ResetRequired) => {
                    self.decoder.reset();
                    continue;
                }
                Err(err) => {
                    return Err(AudioEngineError::Decode(format!(
                        "demux_packet_failed: {err}"
                    )));
                }
            };

            if packet.track_id != self.track_id {
                continue;
            }

            match self.decoder.decode(&packet) {
                Ok(audio_buf) => {
                    let sample_count = audio_buf.samples_interleaved();
                    if sample_count == 0 {
                        continue;
                    }
                    self.scratch.resize(sample_count, f32::MID);
                    audio_buf.copy_to_slice_interleaved(&mut self.scratch);
                    let frames = sample_count / usize::from(self.spec.channels.max(1));
                    self.decoded_frames = self.decoded_frames.saturating_add(frames as u64);
                    return Ok(Some(&self.scratch));
                }
                Err(SymphoniaError::DecodeError(_)) => {
                    // 跳过单个损坏帧继续解码，避免局部帧异常导致整首歌中断。
                    continue;
                }
                Err(SymphoniaError::ResetRequired) => {
                    self.decoder.reset();
                    continue;
                }
                Err(err) => {
                    return Err(AudioEngineError::Decode(format!(
                        "decode_packet_failed: {err}"
                    )));
                }
            }
        }
    }

    /// 精确跳转到目标时间位置并重置解码器内部状态。
    ///
    /// # 参数
    /// - `position`：目标播放位置
    ///
    /// # 返回值
    /// - `AudioEngineResult<Duration>`：跳转后实际落点时间
    pub fn seek(&mut self, position: Duration) -> AudioEngineResult<Duration> {
        let secs = i64::try_from(position.as_secs()).unwrap_or(i64::MAX);
        let time = Time::try_new(secs, position.subsec_nanos())
            .ok_or_else(|| AudioEngineError::Seek("invalid_seek_time".to_string()))?;
        let seeked = self
            .format
            .seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time,
                    track_id: Some(self.track_id),
                },
            )
            .map_err(|err| AudioEngineError::Seek(err.to_string()))?;
        self.decoder.reset();
        self.decoded_frames = if let Some(tb) = self.time_base
            && let Some(actual_time) = tb.calc_time(seeked.actual_ts)
        {
            let secs = actual_time.as_secs_f64().max(0.0);
            (secs * f64::from(self.spec.sample_rate)).round() as u64
        } else {
            seeked.actual_ts.get().max(0) as u64
        };
        Ok(self.current_position())
    }
}
