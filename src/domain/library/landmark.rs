use std::collections::HashMap;
use std::f32::consts::PI;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use realfft::RealFftPlanner;
use serde::{Deserialize, Serialize};
use sqlx::{Row, SqlitePool};
use tokio::sync::watch;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::core::config::settings::Settings;
use crate::core::db::connection::connect;
use crate::core::error::{MeloError, MeloResult};
use crate::domain::player::audio_engine::decoder::SymphoniaTrackDecoder;

#[cfg(test)]
mod tests;

/// Landmark 星座图算法版本号（用于未来参数调整后自动识别需重建曲目）。
pub const LANDMARK_ALGORITHM_VERSION: i64 = 1;

/// 星座图统一目标采样率（Hz，奈奎斯特上限 5512.5 Hz，覆盖绝大多数音乐主旋律与泛音）。
pub const LANDMARK_TARGET_SAMPLE_RATE: u32 = 11_025;

/// STFT 窗长（样本数，约 92.9 ms）。
const FFT_SIZE: usize = 1024;

/// STFT 步长（样本数，约 46.44 ms，约 21.53 帧/秒）。
const HOP_SIZE: usize = 512;

/// 单首曲目最大索引时长上限（秒，30 分钟；`u16` 帧号理论上限约 50 分钟）。
const MAX_INDEX_SECONDS: f64 = 1800.0;

/// 单次识曲查询片段最大分析时长（秒）。
const MAX_QUERY_SECONDS: f64 = 45.0;

/// 6 个对数频段子带（bin 索引范围，每 bin ≈ 10.77 Hz，总覆盖 108 Hz ~ 4522 Hz）。
const SUBBANDS: [(usize, usize); 6] = [
    (10, 24),
    (24, 48),
    (48, 96),
    (96, 180),
    (180, 300),
    (300, 420),
];

/// 时间局部极大值检查半径（帧数，±2 帧 ≈ ±93 ms）。
const PEAK_TIME_NEIGHBORHOOD: usize = 2;

/// 相对当前帧平均子带能量的倍率阈值（过滤平坦底噪）。
const PEAK_MEAN_MULTIPLIER: f32 = 1.12;

/// 绝对对数幅值底噪门限（过滤静音段）。
const PEAK_MIN_LOG_MAGNITUDE: f32 = 0.25;

/// 锚点-目标点配对最小时间间隔（帧数，约 0.14 秒）。
const TARGET_MIN_DT: usize = 3;

/// 锚点-目标点配对最大时间间隔（帧数，约 2.1 秒）。
const TARGET_MAX_DT: usize = 45;

/// 锚点-目标点配对最大频率跨度（bin 数）。
const TARGET_MAX_DF: usize = 180;

/// 每个锚点向后配对的最大目标星点数（控制单曲索引紧凑体积）。
const FAN_OUT: usize = 5;

/// 倒排桶高频剪枝阈值（同一哈希出现在过多曲目时视为公共静音/节拍特征，跳过防退化）。
const MAX_POSTINGS_PER_HASH: usize = 96;

/// 有效识曲命中的最低对齐票数门槛。
pub const MIN_MATCH_ALIGNED_VOTES: u32 = 6;

/// 每条 Landmark 序列化占用的字节数：`u32 hash (4B) + u16 time_frame (2B)`。
const LANDMARK_ENTRY_BYTES: usize = 6;

/// 单条 Landmark 星座图配对特征（紧凑 6 字节持久化）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LandmarkEntry {
    /// 30-bit 特征哈希：`((f1 & 0x3FF) << 20) | ((f2 & 0x3FF) << 10) | (dt & 0x3FF)`。
    pub hash: u32,
    /// 锚点所在 STFT 帧号（`time_seconds = time_frame * HOP_SIZE / LANDMARK_TARGET_SAMPLE_RATE`）。
    pub time_frame: u16,
}

/// 单曲 Landmark 索引覆盖率统计摘要（纯本地 SQLite 检索缓存，绝不写回原音频）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct LandmarkCoverageSummary {
    /// 曲库总曲目数。
    pub total_songs: u64,
    /// 已建立有效 Landmark 星座图索引的曲目数。
    pub indexed_songs: u64,
    /// 尚未建立星座图索引的曲目数。
    pub missing_songs: u64,
    /// 原文件 `file_mtime` 或算法版本已变化、建议增量重建的曲目数。
    pub stale_songs: u64,
    /// 曲库累计星座图特征点总数。
    pub total_landmarks: u64,
    /// SQLite 中 `landmark_blob` 累计占用字节数。
    pub index_bytes: u64,
}

/// 后台 Landmark 星座图索引构建任务状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum LandmarkJobStatus {
    Idle,
    Running,
    Completed,
    Cancelled,
    Failed,
}

/// 后台 Landmark 星座图索引构建任务进度快照。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct LandmarkJobSnapshot {
    /// 本次任务 ID。
    pub job_id: String,
    /// 当前状态。
    pub status: LandmarkJobStatus,
    /// 开始时间（RFC3339）。
    pub started_at: String,
    /// 结束时间（RFC3339；运行中为 `None`）。
    pub finished_at: Option<String>,
    /// 已耗时（毫秒）。
    pub elapsed_ms: u64,
    /// 待处理曲目总数。
    pub total: u64,
    /// 已处理曲目数。
    pub processed: u64,
    /// 成功建立并入库的曲目数。
    pub indexed: u64,
    /// 跳过曲目数。
    pub skipped: u64,
    /// 计算失败曲目数。
    pub failed: u64,
    /// 当前正在处理的曲目标题。
    pub current_title: Option<String>,
    /// 最近一次失败原因（用于排查）。
    pub last_error: Option<String>,
}

/// 后台 Landmark 星座图索引构建启动选项。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct LandmarkIndexOptions {
    /// 是否强制重算已有索引的曲目（默认 `false`，仅补算缺失与过期曲目）。
    #[serde(default)]
    pub force: bool,
    /// 仅计算指定曲库根目录下的曲目（可选）。
    #[serde(default)]
    pub root_id: Option<i64>,
    /// 最多处理的曲目数量（可选）。
    #[serde(default)]
    pub limit: Option<usize>,
}

/// 离线曲库声学识曲单条命中候选结果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct RecognizeMatchItem {
    /// 命中歌曲 ID。
    pub song_id: i64,
    /// 歌曲标题。
    pub title: String,
    /// 艺人名。
    pub artist: Option<String>,
    /// 专辑名。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    /// 歌曲总时长（秒）。
    pub duration_seconds: Option<f64>,
    /// 查询片段开头对应原曲中的精确播放时间偏移（秒）。
    pub offset_seconds: f64,
    /// 综合匹配置信度（`0.0..=1.0`）。
    pub confidence: f64,
    /// 时间对齐峰上的命中星座图配对票数。
    pub aligned_votes: u32,
    /// 参与匹配的查询星座图特征总数。
    pub query_landmarks: usize,
    /// 是否收藏。
    #[serde(default)]
    pub is_favorite: bool,
    /// 半星评分（`0..=10`）。
    #[serde(default)]
    pub rating: u8,
    /// 歌词来源类型。
    pub lyrics_source_kind: String,
}

/// 离线曲库声学识曲响应。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct RecognizeAudioResponse {
    /// 参与识曲的查询片段时长（秒）。
    pub query_duration_seconds: f64,
    /// 提取出的查询星座图特征数量。
    pub query_landmarks: usize,
    /// 当前参与检索的已建索引曲目总数。
    pub indexed_songs: usize,
    /// 本次识曲总耗时（毫秒）。
    pub elapsed_ms: u64,
    /// 按置信度降序排列的命中候选列表。
    pub matches: Vec<RecognizeMatchItem>,
}

/// 倒排索引原始匹配结果（未关联曲目元数据）。
#[derive(Debug, Clone, PartialEq)]
pub struct RawLandmarkMatch {
    /// 命中的歌曲 ID。
    pub song_id: i64,
    /// 查询片段起始位置在原曲中的时间偏移（秒）。
    pub offset_seconds: f64,
    /// 综合置信度（`0.0..=1.0`）。
    pub confidence: f64,
    /// 对齐峰上的累计有效投票数。
    pub aligned_votes: u32,
}

/// 将单条特征的 `(f1, f2, dt)` 打包为 30-bit 哈希键。
#[inline]
fn pack_landmark_hash(f1: usize, f2: usize, dt: usize) -> u32 {
    (((f1 as u32) & 0x3FF) << 20) | (((f2 as u32) & 0x3FF) << 10) | ((dt as u32) & 0x3FF)
}

/// 将 STFT 帧号换算为秒数。
#[inline]
pub fn frame_to_seconds(frame: f64) -> f64 {
    frame * (HOP_SIZE as f64) / f64::from(LANDMARK_TARGET_SAMPLE_RATE)
}

/// 将 Landmark 特征列表编码为紧凑 6 字节/条的小端字节数组（用于 SQLite BLOB 持久化）。
///
/// # 参数
/// - `entries`：Landmark 特征切片
///
/// # 返回值
/// - `Vec<u8>`：紧凑小端字节序列（长度为 `entries.len() * 6`）
pub fn encode_landmarks(entries: &[LandmarkEntry]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(entries.len() * LANDMARK_ENTRY_BYTES);
    for entry in entries {
        bytes.extend_from_slice(&entry.hash.to_le_bytes());
        bytes.extend_from_slice(&entry.time_frame.to_le_bytes());
    }
    bytes
}

/// 将 SQLite BLOB 中的紧凑字节数组还原为 Landmark 特征列表。
///
/// # 参数
/// - `bytes`：持久化字节切片
///
/// # 返回值
/// - `Vec<LandmarkEntry>`：还原后的特征列表
pub fn decode_landmarks(bytes: &[u8]) -> Vec<LandmarkEntry> {
    let (chunks, _) = bytes.as_chunks::<LANDMARK_ENTRY_BYTES>();
    let mut out = Vec::with_capacity(chunks.len());
    for chunk in chunks {
        let hash = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        let time_frame = u16::from_le_bytes([chunk[4], chunk[5]]);
        out.push(LandmarkEntry { hash, time_frame });
    }
    out
}

/// 将任意采样率的单声道 `f32` PCM 经抗混叠重采样到 `LANDMARK_TARGET_SAMPLE_RATE`（11025 Hz）。
///
/// 降采样采用区间箱式均值滤波抑制奈奎斯特以上混叠；升采样采用线性插值。
///
/// # 参数
/// - `samples`：输入单声道 PCM 样本
/// - `src_rate`：输入采样率（Hz）
///
/// # 返回值
/// - `Vec<f32>`：11025 Hz 单声道 PCM 样本
pub fn resample_mono_to_landmark_rate(samples: &[f32], src_rate: u32) -> Vec<f32> {
    if samples.is_empty() || src_rate == 0 {
        return Vec::new();
    }
    if src_rate == LANDMARK_TARGET_SAMPLE_RATE {
        return samples.to_vec();
    }

    let ratio = f64::from(src_rate) / f64::from(LANDMARK_TARGET_SAMPLE_RATE);
    let out_len = ((samples.len() as f64) / ratio).floor() as usize;
    if out_len == 0 {
        return Vec::new();
    }

    let mut out = Vec::with_capacity(out_len);
    if ratio > 1.0 {
        // 降采样：对每个目标输出步进对应的源区间做箱式均值，简单高效地抑制高频混叠。
        for i in 0..out_len {
            let start_f = (i as f64) * ratio;
            let end_f = ((i + 1) as f64) * ratio;
            let start = (start_f.floor() as usize).min(samples.len() - 1);
            let end = (end_f.ceil() as usize).clamp(start + 1, samples.len());
            let mut sum = 0.0f32;
            for &s in &samples[start..end] {
                sum += s;
            }
            out.push(sum / ((end - start) as f32));
        }
    } else {
        // 升采样：线性插值。
        for i in 0..out_len {
            let pos = (i as f64) * ratio;
            let idx = (pos.floor() as usize).min(samples.len() - 1);
            let frac = (pos - idx as f64) as f32;
            let next = (idx + 1).min(samples.len() - 1);
            out.push(samples[idx] * (1.0 - frac) + samples[next] * frac);
        }
    }
    out
}

/// 从单声道 `f32` PCM 样本计算 Landmark 星座图特征列表（纯函数，便于单测与实时采集共用）。
///
/// 算法流程：
/// 1. 抗混叠重采样至 11025 Hz 并移除直流分量；
/// 2. 使用 `realfft` 执行 1024 点 Hann 窗 STFT（步长 512）；
/// 3. 在 6 个对数频段子带内提取时频局部极大值亮星点；
/// 4. 锚点与前方目标窗口内亮星点两两配对生成 `(f1, f2, dt)` 哈希特征。
///
/// # 参数
/// - `samples`：输入单声道 PCM 样本
/// - `sample_rate`：输入采样率（Hz）
///
/// # 返回值
/// - `Vec<LandmarkEntry>`：按时间顺序排列的星座图配对特征列表
pub fn compute_landmarks_from_mono_pcm(samples: &[f32], sample_rate: u32) -> Vec<LandmarkEntry> {
    let mono = resample_mono_to_landmark_rate(samples, sample_rate);
    if mono.len() < FFT_SIZE {
        return Vec::new();
    }

    let num_frames = ((mono.len() - FFT_SIZE) / HOP_SIZE + 1).min(u16::MAX as usize);
    if num_frames <= TARGET_MIN_DT {
        return Vec::new();
    }

    // 预计算 Hann 窗与 realfft 计划器
    let hann: Vec<f32> = (0..FFT_SIZE)
        .map(|i| 0.5 * (1.0 - (2.0 * PI * (i as f32) / ((FFT_SIZE - 1) as f32)).cos()))
        .collect();
    let mut planner = RealFftPlanner::<f32>::new();
    let r2c = planner.plan_fft_forward(FFT_SIZE);
    let mut input_buf = r2c.make_input_vec();
    let mut spectrum = r2c.make_output_vec();
    let mut scratch = r2c.make_scratch_vec();

    // 阶段 1：逐帧在 6 个对数子带内记录最强峰值 (bin, log_magnitude)
    let mut band_peaks: Vec<[(usize, f32); 6]> = Vec::with_capacity(num_frames);
    let mut frame_means: Vec<f32> = Vec::with_capacity(num_frames);

    for frame_idx in 0..num_frames {
        let offset = frame_idx * HOP_SIZE;
        let slice = &mono[offset..offset + FFT_SIZE];

        // 移除帧内直流偏置，防止低频泄漏
        let mean = slice.iter().copied().sum::<f32>() / (FFT_SIZE as f32);
        for i in 0..FFT_SIZE {
            input_buf[i] = (slice[i] - mean) * hann[i];
        }

        if r2c
            .process_with_scratch(&mut input_buf, &mut spectrum, &mut scratch)
            .is_err()
        {
            band_peaks.push([(0, 0.0); 6]);
            frame_means.push(0.0);
            continue;
        }

        let mut peaks = [(0usize, 0.0f32); 6];
        let mut sum_mag = 0.0f32;
        for (band_idx, &(lo, hi)) in SUBBANDS.iter().enumerate() {
            let mut best_bin = lo;
            let mut best_val = 0.0f32;
            let upper = hi.min(spectrum.len());
            for (bin, c) in spectrum.iter().enumerate().take(upper).skip(lo) {
                let mag = (c.re * c.re + c.im * c.im).sqrt();
                let log_mag = (1.0 + mag * 100.0).ln();
                if log_mag > best_val {
                    best_val = log_mag;
                    best_bin = bin;
                }
            }
            peaks[band_idx] = (best_bin, best_val);
            sum_mag += best_val;
        }
        band_peaks.push(peaks);
        frame_means.push(sum_mag / (SUBBANDS.len() as f32));
    }

    // 阶段 2：时间邻域局部极大值 + 自适应能量门限筛选亮星点 (time_frame, freq_bin)
    let mut stars: Vec<(usize, usize)> = Vec::with_capacity(num_frames * 2);
    for t in 0..num_frames {
        let threshold = (frame_means[t] * PEAK_MEAN_MULTIPLIER).max(PEAK_MIN_LOG_MAGNITUDE);
        let t_lo = t.saturating_sub(PEAK_TIME_NEIGHBORHOOD);
        let t_hi = (t + PEAK_TIME_NEIGHBORHOOD).min(num_frames - 1);

        for band_idx in 0..SUBBANDS.len() {
            let (bin, val) = band_peaks[t][band_idx];
            if val < threshold {
                continue;
            }
            let mut is_local_max = true;
            for nb in band_peaks.iter().take(t_hi + 1).skip(t_lo) {
                if nb[band_idx].1 > val {
                    is_local_max = false;
                    break;
                }
            }
            if is_local_max {
                stars.push((t, bin));
            }
        }
    }

    // 阶段 3：锚点与前方目标窗口内亮星点配对生成 Landmark 哈希
    let mut entries = Vec::with_capacity(stars.len() * 3);
    for i in 0..stars.len() {
        let (t1, f1) = stars[i];
        let Ok(t1_u16) = u16::try_from(t1) else {
            break;
        };
        let mut paired = 0usize;
        for &(t2, f2) in &stars[i + 1..] {
            let dt = t2.saturating_sub(t1);
            if dt < TARGET_MIN_DT {
                continue;
            }
            if dt > TARGET_MAX_DT {
                break;
            }
            if f1.abs_diff(f2) > TARGET_MAX_DF {
                continue;
            }
            entries.push(LandmarkEntry {
                hash: pack_landmark_hash(f1, f2, dt),
                time_frame: t1_u16,
            });
            paired += 1;
            if paired >= FAN_OUT {
                break;
            }
        }
    }

    entries
}

/// 通过 `SymphoniaTrackDecoder` 流式解码并混为 11025 Hz 单声道 PCM，再提取 Landmark 星座图。
fn compute_landmarks_from_decoder(
    decoder: &mut SymphoniaTrackDecoder,
    max_seconds: f64,
) -> MeloResult<(Vec<LandmarkEntry>, f64)> {
    let spec = decoder.spec().clone();
    if spec.sample_rate == 0 || spec.channels == 0 {
        return Err(MeloError::Message(
            "invalid_audio_stream_spec_for_landmark".to_string(),
        ));
    }

    let channels = usize::from(spec.channels);
    let max_src_frames = (max_seconds * f64::from(spec.sample_rate)) as u64;
    let ratio = f64::from(spec.sample_rate) / f64::from(LANDMARK_TARGET_SAMPLE_RATE);

    // 边解码边混单声道并实时箱式降采样到 11025 Hz，避免整首高码率 FLAC 占用过大临时内存。
    let mut mono_11k = Vec::with_capacity(
        ((spec
            .duration_seconds
            .unwrap_or(max_seconds)
            .min(max_seconds))
            * f64::from(LANDMARK_TARGET_SAMPLE_RATE)) as usize,
    );
    let mut frames_read: u64 = 0;

    if ratio >= 1.0 {
        let mut accum_sum = 0.0f32;
        let mut accum_count = 0usize;
        let mut next_boundary = ratio;

        while frames_read < max_src_frames {
            let Some(packet) = decoder.next_pcm_packet()? else {
                break;
            };
            if packet.is_empty() {
                continue;
            }
            let packet_frames = (packet.len() / channels) as u64;
            let take_frames = packet_frames.min(max_src_frames.saturating_sub(frames_read));
            for f in 0..(take_frames as usize) {
                let base = f * channels;
                let mut sample = 0.0f32;
                for ch in 0..channels {
                    sample += packet[base + ch];
                }
                sample /= channels as f32;
                accum_sum += sample;
                accum_count += 1;
                frames_read += 1;
                if (frames_read as f64) >= next_boundary {
                    mono_11k.push(accum_sum / (accum_count as f32));
                    accum_sum = 0.0;
                    accum_count = 0;
                    next_boundary += ratio;
                }
            }
        }
        if accum_count > 0 {
            mono_11k.push(accum_sum / (accum_count as f32));
        }
    } else {
        // 源采样率低于 11025 Hz 时直接收集后升采样
        let mut raw_mono = Vec::new();
        while frames_read < max_src_frames {
            let Some(packet) = decoder.next_pcm_packet()? else {
                break;
            };
            if packet.is_empty() {
                continue;
            }
            let packet_frames = (packet.len() / channels) as u64;
            let take_frames = packet_frames.min(max_src_frames.saturating_sub(frames_read));
            for f in 0..(take_frames as usize) {
                let base = f * channels;
                let mut sample = 0.0f32;
                for ch in 0..channels {
                    sample += packet[base + ch];
                }
                raw_mono.push(sample / (channels as f32));
                frames_read += 1;
            }
        }
        mono_11k = resample_mono_to_landmark_rate(&raw_mono, spec.sample_rate);
    }

    let decoded_duration = frames_read as f64 / f64::from(spec.sample_rate);
    let duration_seconds = spec
        .duration_seconds
        .filter(|d| *d > 0.0)
        .unwrap_or(decoded_duration);
    let entries = compute_landmarks_from_mono_pcm(&mono_11k, LANDMARK_TARGET_SAMPLE_RATE);
    Ok((entries, duration_seconds))
}

/// 严格只读打开本地音频文件并计算 Landmark 星座图特征（绝不修改原文件）。
///
/// # 参数
/// - `path`：本地音频文件路径
///
/// # 返回值
/// - `MeloResult<(Vec<LandmarkEntry>, f64)>`：`(星座图特征列表, 音频时长秒)`
pub fn compute_landmarks_from_path(path: &Path) -> MeloResult<(Vec<LandmarkEntry>, f64)> {
    let mut decoder = SymphoniaTrackDecoder::open(path)?;
    compute_landmarks_from_decoder(&mut decoder, MAX_INDEX_SECONDS)
}

/// 从上传的音频片段原始字节计算 Landmark 星座图特征（支持 WAV/MP3/FLAC/M4A/OGG/AAC）。
///
/// # 参数
/// - `bytes`：音频片段原始字节
/// - `ext_hint`：可选扩展名提示（如 `"wav"`、`"mp3"`）
///
/// # 返回值
/// - `MeloResult<(Vec<LandmarkEntry>, f64)>`：`(星座图特征列表, 片段时长秒)`
pub fn compute_landmarks_from_bytes(
    bytes: Vec<u8>,
    ext_hint: Option<&str>,
) -> MeloResult<(Vec<LandmarkEntry>, f64)> {
    let mut decoder = SymphoniaTrackDecoder::open_bytes(bytes, ext_hint)?;
    compute_landmarks_from_decoder(&mut decoder, MAX_QUERY_SECONDS)
}

/// 进程内 Landmark 星座图倒排索引（支持按需懒加载与毫秒级时间差直方图投票匹配）。
#[derive(Debug, Default)]
pub struct LandmarkInvertedIndex {
    /// `landmark_hash -> Vec<(song_id, db_time_frame)>`
    postings: HashMap<u32, Vec<(i64, u16)>>,
    /// 已载入倒排表的曲目数量。
    indexed_songs: usize,
    /// 数据库指纹标记 `(row_count, max_computed_at)`，用于检测脏刷新。
    db_version_marker: (i64, String),
}

impl LandmarkInvertedIndex {
    /// 创建空倒排索引。
    pub fn new() -> Self {
        Self::default()
    }

    /// 返回当前已载入的曲目数。
    pub fn indexed_songs(&self) -> usize {
        self.indexed_songs
    }

    /// 向倒排索引插入一首歌曲的全部星座图特征。
    ///
    /// # 参数
    /// - `song_id`：歌曲 ID
    /// - `entries`：该歌曲的 Landmark 特征列表
    ///
    /// # 返回值
    /// - 无
    pub fn insert_song(&mut self, song_id: i64, entries: &[LandmarkEntry]) {
        if entries.is_empty() {
            return;
        }
        self.indexed_songs += 1;
        for &entry in entries {
            self.postings
                .entry(entry.hash)
                .or_default()
                .push((song_id, entry.time_frame));
        }
    }

    /// 基于查询片段的星座图特征在倒排表中执行时间偏移直方图投票匹配，返回 Top-K 命中结果。
    ///
    /// 原理：
    /// - 若查询片段来自曲库中某首歌偏移 `T` 处，则命中的大量 `(db_t, q_t)` 对会满足 `db_t - q_t ≈ T`；
    /// - 按 `bin = (db_t - q_t) / 2` 分桶投票并将峰顶与 `±1` 相邻桶聚合，吸收 ±1 帧边界抖动；
    /// - 结合对齐峰绝对票数、查询覆盖率与相对次优峰的信噪比计算综合置信度，显著压低噪声误报。
    ///
    /// # 参数
    /// - `query`：查询片段提取出的 Landmark 特征切片
    /// - `top_k`：最多返回的候选数量
    ///
    /// # 返回值
    /// - `Vec<RawLandmarkMatch>`：按置信度降序排列的命中列表
    pub fn match_landmarks(&self, query: &[LandmarkEntry], top_k: usize) -> Vec<RawLandmarkMatch> {
        if query.is_empty() || self.indexed_songs == 0 || top_k == 0 {
            return Vec::new();
        }

        // 统计每个 (song_id, offset_bin) 的命中票数
        let mut song_histograms: HashMap<i64, HashMap<i32, u32>> = HashMap::new();
        for &q in query {
            let Some(posting) = self.postings.get(&q.hash) else {
                continue;
            };
            if posting.len() > MAX_POSTINGS_PER_HASH {
                continue;
            }
            let q_t = i32::from(q.time_frame);
            for &(song_id, db_t) in posting {
                let delta = i32::from(db_t) - q_t;
                // 仅允许有效正向（或轻微负向边界抖动）偏移
                if delta < -25 {
                    continue;
                }
                let bin = delta.div_euclid(2);
                *song_histograms
                    .entry(song_id)
                    .or_default()
                    .entry(bin)
                    .or_insert(0) += 1;
            }
        }

        let query_len = query.len().max(1) as f64;
        let mut scored = Vec::with_capacity(song_histograms.len());

        for (song_id, hist) in song_histograms {
            // 找主对齐峰（峰顶 + 左右 ±1 相邻 bin 聚合）
            let mut best_bin = 0i32;
            let mut best_votes = 0u32;
            for (&bin, &center_votes) in &hist {
                if center_votes < 2 && hist.len() > 8 {
                    continue;
                }
                let agg = center_votes
                    + hist.get(&(bin - 1)).copied().unwrap_or(0)
                    + hist.get(&(bin + 1)).copied().unwrap_or(0);
                if agg > best_votes {
                    best_votes = agg;
                    best_bin = bin;
                }
            }

            if best_votes < MIN_MATCH_ALIGNED_VOTES {
                continue;
            }

            // 查找远离主峰（距离 >= 3 bin）的次高峰用于估算信噪比（防止随机噪声撞桶）
            let mut second_peak = 0u32;
            for (&bin, &center_votes) in &hist {
                if (bin - best_bin).abs() < 3 {
                    continue;
                }
                let agg = center_votes
                    + hist.get(&(bin - 1)).copied().unwrap_or(0)
                    + hist.get(&(bin + 1)).copied().unwrap_or(0);
                if agg > second_peak {
                    second_peak = agg;
                }
            }

            // 置信度融合：
            // 1. 绝对票数饱和分（30 票即趋近高置信）
            // 2. 查询特征覆盖率（干净片段通常 15%~60%，带噪录音 3%~15%）
            // 3. 主峰相对次高峰的突出度（尖锐峰 -> 高置信，平坦随机分布 -> 惩罚）
            let vote_score = (f64::from(best_votes) / 36.0).min(1.0);
            let coverage_score = ((f64::from(best_votes) / query_len) * 4.0).min(1.0);
            let snr = f64::from(best_votes) / f64::from(second_peak.max(1));
            let sharpness_score = ((snr - 1.2) / 3.5).clamp(0.0, 1.0);

            // 若主峰不够尖锐且票数很低，视为偶然撞桶丢弃
            if best_votes < 12 && snr < 1.6 {
                continue;
            }

            let confidence = (0.45 * vote_score + 0.30 * coverage_score + 0.25 * sharpness_score)
                .clamp(0.0, 1.0);
            let confidence = (confidence * 10_000.0).round() / 10_000.0;
            let offset_frames = (best_bin * 2).max(0) as f64;
            let offset_seconds = (frame_to_seconds(offset_frames) * 100.0).round() / 100.0;

            scored.push(RawLandmarkMatch {
                song_id,
                offset_seconds,
                confidence,
                aligned_votes: best_votes,
            });
        }

        scored.sort_by(|a, b| {
            b.confidence
                .partial_cmp(&a.confidence)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.aligned_votes.cmp(&a.aligned_votes))
                .then_with(|| a.song_id.cmp(&b.song_id))
        });
        scored.truncate(top_k);
        scored
    }
}

/// 查询曲库 Landmark 星座图索引覆盖率统计。
///
/// # 参数
/// - `settings`：应用配置
///
/// # 返回值
/// - `MeloResult<LandmarkCoverageSummary>`：覆盖率与本地索引体积摘要
pub async fn get_landmark_coverage(settings: &Settings) -> MeloResult<LandmarkCoverageSummary> {
    let pool = connect(settings).await?;
    let row = sqlx::query(
        "SELECT
            (SELECT COUNT(*) FROM songs) AS total_songs,
            (SELECT COUNT(*) FROM song_landmarks WHERE landmark_count > 0) AS indexed_songs,
            (SELECT COUNT(*)
             FROM songs s
             LEFT JOIN song_landmarks sl ON sl.song_id = s.id
             WHERE sl.song_id IS NULL OR sl.landmark_count <= 0) AS missing_songs,
            (SELECT COUNT(*)
             FROM songs s
             INNER JOIN song_landmarks sl ON sl.song_id = s.id
             WHERE sl.algorithm_version != ? OR (sl.file_mtime > 0 AND sl.file_mtime != s.file_mtime)) AS stale_songs,
            (SELECT COALESCE(SUM(landmark_count), 0) FROM song_landmarks) AS total_landmarks,
            (SELECT COALESCE(SUM(LENGTH(landmark_blob)), 0) FROM song_landmarks) AS index_bytes",
    )
    .bind(LANDMARK_ALGORITHM_VERSION)
    .fetch_one(&pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    Ok(LandmarkCoverageSummary {
        total_songs: row.try_get::<i64, _>("total_songs").unwrap_or(0).max(0) as u64,
        indexed_songs: row.try_get::<i64, _>("indexed_songs").unwrap_or(0).max(0) as u64,
        missing_songs: row.try_get::<i64, _>("missing_songs").unwrap_or(0).max(0) as u64,
        stale_songs: row.try_get::<i64, _>("stale_songs").unwrap_or(0).max(0) as u64,
        total_landmarks: row.try_get::<i64, _>("total_landmarks").unwrap_or(0).max(0) as u64,
        index_bytes: row.try_get::<i64, _>("index_bytes").unwrap_or(0).max(0) as u64,
    })
}

/// 将单曲计算出的 Landmark 星座图持久化到 SQLite `song_landmarks` 表。
pub async fn upsert_song_landmarks(
    pool: &SqlitePool,
    song_id: i64,
    entries: &[LandmarkEntry],
    duration_seconds: f64,
    file_mtime: i64,
    file_size: i64,
) -> MeloResult<()> {
    let blob = encode_landmarks(entries);
    let now = current_rfc3339();
    sqlx::query(
        "INSERT INTO song_landmarks (
            song_id, landmark_blob, landmark_count, duration_seconds,
            algorithm_version, file_mtime, file_size, computed_at
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(song_id) DO UPDATE SET
            landmark_blob = excluded.landmark_blob,
            landmark_count = excluded.landmark_count,
            duration_seconds = excluded.duration_seconds,
            algorithm_version = excluded.algorithm_version,
            file_mtime = excluded.file_mtime,
            file_size = excluded.file_size,
            computed_at = excluded.computed_at",
    )
    .bind(song_id)
    .bind(blob)
    .bind(entries.len() as i64)
    .bind(duration_seconds)
    .bind(LANDMARK_ALGORITHM_VERSION)
    .bind(file_mtime)
    .bind(file_size)
    .bind(&now)
    .execute(pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;
    Ok(())
}

/// 后台 Landmark 星座图索引管理器（托管懒加载内存倒排表与低优先级增量计算任务）。
#[derive(Clone, Default)]
pub struct LandmarkIndexManager {
    state: Arc<Mutex<LandmarkManagerState>>,
    index_cache: Arc<tokio::sync::RwLock<LandmarkInvertedIndex>>,
}

#[derive(Default)]
struct LandmarkManagerState {
    running: bool,
    cancel_flag: Option<Arc<AtomicBool>>,
    snapshot: Option<LandmarkJobSnapshot>,
}

struct PendingLandmarkSong {
    song_id: i64,
    title: String,
    path: PathBuf,
    file_mtime: i64,
    file_size: i64,
}

impl LandmarkIndexManager {
    /// 创建新的 Landmark 索引管理器实例。
    pub fn new() -> Self {
        Self::default()
    }

    /// 判断当前是否有后台索引构建任务正在运行。
    pub fn is_running(&self) -> bool {
        self.state
            .lock()
            .map(|guard| guard.running)
            .unwrap_or(false)
    }

    /// 获取最近一次或正在运行的任务进度快照。
    pub fn snapshot(&self) -> Option<LandmarkJobSnapshot> {
        self.state
            .lock()
            .ok()
            .and_then(|guard| guard.snapshot.clone())
    }

    /// 请求取消当前正在进行的后台构建任务。
    pub fn cancel(&self) -> bool {
        let guard = match self.state.lock() {
            Ok(g) => g,
            Err(_) => return false,
        };
        if !guard.running {
            return false;
        }
        if let Some(flag) = &guard.cancel_flag {
            flag.store(true, Ordering::SeqCst);
            return true;
        }
        false
    }

    /// 使内存倒排表失效，下次识曲时按需重新从 SQLite 载入。
    pub async fn invalidate_cache(&self) {
        let mut guard = self.index_cache.write().await;
        *guard = LandmarkInvertedIndex::new();
    }

    /// 启动后台低优先级 Landmark 星座图构建任务（若已有任务在跑则直接返回其快照）。
    ///
    /// # 参数
    /// - `settings`：应用配置
    /// - `options`：可选重算/根目录/上限过滤参数
    ///
    /// # 返回值
    /// - `LandmarkJobSnapshot`：启动后的任务快照
    pub fn start_background_index(
        &self,
        settings: Settings,
        options: LandmarkIndexOptions,
    ) -> LandmarkJobSnapshot {
        let (snapshot, cancel_flag, _tx) = {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if guard.running
                && let Some(existing) = guard.snapshot.clone()
            {
                return existing;
            }
            let cancel_flag = Arc::new(AtomicBool::new(false));
            let snapshot = LandmarkJobSnapshot {
                job_id: Uuid::new_v4().to_string(),
                status: LandmarkJobStatus::Running,
                started_at: current_rfc3339(),
                finished_at: None,
                elapsed_ms: 0,
                total: 0,
                processed: 0,
                indexed: 0,
                skipped: 0,
                failed: 0,
                current_title: None,
                last_error: None,
            };
            guard.running = true;
            guard.cancel_flag = Some(Arc::clone(&cancel_flag));
            guard.snapshot = Some(snapshot.clone());
            let (tx, _rx) = watch::channel(snapshot.clone());
            (snapshot, cancel_flag, tx)
        };

        let manager = self.clone();
        tokio::spawn(async move {
            manager
                .run_background_index(settings, options, cancel_flag)
                .await;
        });
        snapshot
    }

    async fn run_background_index(
        &self,
        settings: Settings,
        options: LandmarkIndexOptions,
        cancel_flag: Arc<AtomicBool>,
    ) {
        let started = Instant::now();
        let result = self
            .execute_index_loop(&settings, &options, &cancel_flag, started)
            .await;

        {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            guard.running = false;
            guard.cancel_flag = None;
            if let Some(snap) = guard.snapshot.as_mut() {
                snap.elapsed_ms = started.elapsed().as_millis() as u64;
                snap.finished_at = Some(current_rfc3339());
                snap.current_title = None;
                match result {
                    Ok(cancelled) => {
                        snap.status = if cancelled {
                            LandmarkJobStatus::Cancelled
                        } else {
                            LandmarkJobStatus::Completed
                        };
                    }
                    Err(err) => {
                        snap.status = LandmarkJobStatus::Failed;
                        snap.last_error = Some(err.to_string());
                    }
                }
            }
        }
        // 后台构建结束后清理缓存，下一次识曲自动载入最新星座图
        self.invalidate_cache().await;
    }

    async fn execute_index_loop(
        &self,
        settings: &Settings,
        options: &LandmarkIndexOptions,
        cancel_flag: &Arc<AtomicBool>,
        started: Instant,
    ) -> MeloResult<bool> {
        let pool = connect(settings).await?;
        let pending = select_pending_landmark_songs(&pool, options).await?;
        let total = pending.len() as u64;
        self.update_snapshot(|snap| {
            snap.total = total;
            snap.elapsed_ms = started.elapsed().as_millis() as u64;
        });

        for item in pending {
            if cancel_flag.load(Ordering::SeqCst) {
                return Ok(true);
            }
            self.update_snapshot(|snap| {
                snap.current_title = Some(item.title.clone());
                snap.elapsed_ms = started.elapsed().as_millis() as u64;
            });

            if !item.path.exists() {
                self.update_snapshot(|snap| {
                    snap.processed += 1;
                    snap.skipped += 1;
                });
                continue;
            }

            let path = item.path.clone();
            let compute_res = tokio::task::spawn_blocking(move || {
                let meta = fs::metadata(&path).ok();
                let actual_size = meta.as_ref().map(|m| m.len() as i64);
                let actual_mtime = meta.as_ref().and_then(|m| {
                    m.modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_secs() as i64)
                });
                let computed = compute_landmarks_from_path(&path)?;
                Ok::<_, MeloError>((computed, actual_mtime, actual_size))
            })
            .await
            .map_err(|err| MeloError::Message(format!("landmark_worker_join_failed: {err}")))?;

            match compute_res {
                Ok(((entries, duration_seconds), actual_mtime, actual_size)) => {
                    if entries.is_empty() {
                        self.update_snapshot(|snap| {
                            snap.processed += 1;
                            snap.skipped += 1;
                        });
                    } else {
                        let mtime = actual_mtime.unwrap_or(item.file_mtime);
                        let size = actual_size.unwrap_or(item.file_size);
                        upsert_song_landmarks(
                            &pool,
                            item.song_id,
                            &entries,
                            duration_seconds,
                            mtime,
                            size,
                        )
                        .await?;
                        self.update_snapshot(|snap| {
                            snap.processed += 1;
                            snap.indexed += 1;
                            snap.elapsed_ms = started.elapsed().as_millis() as u64;
                        });
                    }
                }
                Err(err) => {
                    self.update_snapshot(|snap| {
                        snap.processed += 1;
                        snap.failed += 1;
                        snap.last_error = Some(format!("{}: {err}", item.title));
                        snap.elapsed_ms = started.elapsed().as_millis() as u64;
                    });
                }
            }

            // 低优先级礼让，避免满载抢占音频播放解码与交互请求
            tokio::time::sleep(Duration::from_millis(5)).await;
        }

        Ok(cancel_flag.load(Ordering::SeqCst))
    }

    fn update_snapshot(&self, f: impl FnOnce(&mut LandmarkJobSnapshot)) {
        if let Ok(mut guard) = self.state.lock()
            && let Some(snap) = guard.snapshot.as_mut()
        {
            f(snap);
        }
    }

    /// 确保进程内倒排表与 SQLite 最新快照一致（懒加载；未变动时直接命中缓存）。
    async fn ensure_index_loaded(&self, settings: &Settings) -> MeloResult<()> {
        let pool = connect(settings).await?;
        let marker = query_landmark_db_marker(&pool).await?;
        {
            let guard = self.index_cache.read().await;
            if guard.db_version_marker == marker && (guard.indexed_songs > 0 || marker.0 == 0) {
                return Ok(());
            }
        }

        let rows = sqlx::query(
            "SELECT song_id, landmark_blob
             FROM song_landmarks
             WHERE landmark_count > 0",
        )
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        let built = tokio::task::spawn_blocking(move || {
            let mut idx = LandmarkInvertedIndex::new();
            idx.db_version_marker = marker;
            for row in rows {
                let song_id: i64 = row.try_get("song_id").unwrap_or_default();
                let blob: Vec<u8> = row.try_get("landmark_blob").unwrap_or_default();
                let entries = decode_landmarks(&blob);
                idx.insert_song(song_id, &entries);
            }
            idx
        })
        .await
        .map_err(|err| MeloError::Message(format!("landmark_index_build_failed: {err}")))?;

        let mut guard = self.index_cache.write().await;
        *guard = built;
        Ok(())
    }

    /// 对上传的音频片段原始字节执行纯本地曲库声学识曲。
    ///
    /// # 参数
    /// - `settings`：应用配置
    /// - `bytes`：音频片段原始字节
    /// - `ext_hint`：可选扩展名提示
    /// - `top_k`：最多返回的候选数量（默认 5，上限 20）
    ///
    /// # 返回值
    /// - `MeloResult<RecognizeAudioResponse>`：识曲结果（含精确时间偏移与曲目元数据）
    pub async fn recognize_audio_bytes(
        &self,
        settings: &Settings,
        bytes: Vec<u8>,
        ext_hint: Option<String>,
        top_k: usize,
    ) -> MeloResult<RecognizeAudioResponse> {
        let started = Instant::now();
        let (query_landmarks, query_duration) = tokio::task::spawn_blocking(move || {
            compute_landmarks_from_bytes(bytes, ext_hint.as_deref())
        })
        .await
        .map_err(|err| MeloError::Message(format!("recognize_decode_join_failed: {err}")))??;

        self.match_and_enrich(
            settings,
            &query_landmarks,
            query_duration,
            top_k.clamp(1, 20),
            started,
        )
        .await
    }

    /// 对本地音频文件路径执行曲库内离线识曲（供 CLI 或自动化测试调用）。
    ///
    /// # 参数
    /// - `settings`：应用配置
    /// - `path`：音频片段路径
    /// - `top_k`：最多返回候选数
    ///
    /// # 返回值
    /// - `MeloResult<RecognizeAudioResponse>`：识曲结果
    pub async fn recognize_audio_path(
        &self,
        settings: &Settings,
        path: PathBuf,
        top_k: usize,
    ) -> MeloResult<RecognizeAudioResponse> {
        let started = Instant::now();
        let (query_landmarks, query_duration) = tokio::task::spawn_blocking(move || {
            let mut decoder = SymphoniaTrackDecoder::open(&path)?;
            compute_landmarks_from_decoder(&mut decoder, MAX_QUERY_SECONDS)
        })
        .await
        .map_err(|err| MeloError::Message(format!("recognize_path_join_failed: {err}")))??;

        self.match_and_enrich(
            settings,
            &query_landmarks,
            query_duration,
            top_k.clamp(1, 20),
            started,
        )
        .await
    }

    /// 直接对单声道 `f32` PCM 样本执行本地曲库识曲（供实时麦克风/Loopback 采集循环调用）。
    ///
    /// # 参数
    /// - `settings`：应用配置
    /// - `pcm_mono`：单声道 PCM 样本
    /// - `sample_rate`：采样率（Hz）
    /// - `top_k`：最多返回候选数
    ///
    /// # 返回值
    /// - `MeloResult<RecognizeAudioResponse>`：识曲结果
    pub async fn recognize_mono_pcm(
        &self,
        settings: &Settings,
        pcm_mono: Vec<f32>,
        sample_rate: u32,
        top_k: usize,
    ) -> MeloResult<RecognizeAudioResponse> {
        let started = Instant::now();
        let query_duration = if sample_rate > 0 {
            pcm_mono.len() as f64 / f64::from(sample_rate)
        } else {
            0.0
        };
        let query_landmarks = tokio::task::spawn_blocking(move || {
            compute_landmarks_from_mono_pcm(&pcm_mono, sample_rate)
        })
        .await
        .map_err(|err| MeloError::Message(format!("recognize_pcm_join_failed: {err}")))?;

        self.match_and_enrich(
            settings,
            &query_landmarks,
            query_duration,
            top_k.clamp(1, 20),
            started,
        )
        .await
    }

    async fn match_and_enrich(
        &self,
        settings: &Settings,
        query_landmarks: &[LandmarkEntry],
        query_duration_seconds: f64,
        top_k: usize,
        started: Instant,
    ) -> MeloResult<RecognizeAudioResponse> {
        self.ensure_index_loaded(settings).await?;
        let (raw_matches, indexed_songs) = {
            let guard = self.index_cache.read().await;
            (
                guard.match_landmarks(query_landmarks, top_k),
                guard.indexed_songs(),
            )
        };

        let matches =
            enrich_recognize_matches(settings, &raw_matches, query_landmarks.len()).await?;
        Ok(RecognizeAudioResponse {
            query_duration_seconds: (query_duration_seconds * 100.0).round() / 100.0,
            query_landmarks: query_landmarks.len(),
            indexed_songs,
            elapsed_ms: started.elapsed().as_millis() as u64,
            matches,
        })
    }
}

async fn query_landmark_db_marker(pool: &SqlitePool) -> MeloResult<(i64, String)> {
    let row = sqlx::query(
        "SELECT COUNT(*) AS cnt, COALESCE(MAX(computed_at), '') AS latest
         FROM song_landmarks
         WHERE landmark_count > 0",
    )
    .fetch_one(pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;
    let cnt: i64 = row.try_get("cnt").unwrap_or(0);
    let latest: String = row.try_get("latest").unwrap_or_default();
    Ok((cnt, latest))
}

async fn select_pending_landmark_songs(
    pool: &SqlitePool,
    options: &LandmarkIndexOptions,
) -> MeloResult<Vec<PendingLandmarkSong>> {
    let mut sql = String::from(
        "SELECT s.id, s.title, s.path, s.file_mtime, s.file_size
         FROM songs s
         LEFT JOIN song_landmarks sl ON sl.song_id = s.id
         WHERE 1 = 1",
    );
    if !options.force {
        sql.push_str(
            " AND (sl.song_id IS NULL
                   OR sl.landmark_count <= 0
                   OR sl.algorithm_version != ?
                   OR (sl.file_mtime > 0 AND sl.file_mtime != s.file_mtime))",
        );
    }
    if options.root_id.is_some() {
        sql.push_str(" AND s.root_id = ?");
    }
    sql.push_str(" ORDER BY s.id ASC");
    if options.limit.is_some() {
        sql.push_str(" LIMIT ?");
    }

    let mut q = sqlx::query(sqlx::AssertSqlSafe(sql));
    if !options.force {
        q = q.bind(LANDMARK_ALGORITHM_VERSION);
    }
    if let Some(root_id) = options.root_id {
        q = q.bind(root_id);
    }
    if let Some(limit) = options.limit {
        q = q.bind(limit as i64);
    }

    let rows = q
        .fetch_all(pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        out.push(PendingLandmarkSong {
            song_id: row.try_get("id").unwrap_or_default(),
            title: row.try_get("title").unwrap_or_default(),
            path: PathBuf::from(row.try_get::<String, _>("path").unwrap_or_default()),
            file_mtime: row.try_get("file_mtime").unwrap_or(0),
            file_size: row.try_get("file_size").unwrap_or(0),
        });
    }
    Ok(out)
}

async fn enrich_recognize_matches(
    settings: &Settings,
    raw: &[RawLandmarkMatch],
    query_landmarks: usize,
) -> MeloResult<Vec<RecognizeMatchItem>> {
    if raw.is_empty() {
        return Ok(Vec::new());
    }
    let pool = connect(settings).await?;
    let mut out = Vec::with_capacity(raw.len());
    for item in raw {
        let row = sqlx::query(
            "SELECT s.id, s.title, a.name AS artist, al.title AS album,
                    s.duration_seconds, s.is_favorite, s.rating, s.lyrics_source_kind
             FROM songs s
             LEFT JOIN artists a ON a.id = s.artist_id
             LEFT JOIN albums al ON al.id = s.album_id
             WHERE s.id = ?
             LIMIT 1",
        )
        .bind(item.song_id)
        .fetch_optional(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        if let Some(row) = row {
            out.push(RecognizeMatchItem {
                song_id: row.try_get("id").unwrap_or(item.song_id),
                title: row.try_get("title").unwrap_or_default(),
                artist: row.try_get("artist").unwrap_or(None),
                album: row.try_get("album").unwrap_or(None),
                duration_seconds: row.try_get("duration_seconds").unwrap_or(None),
                offset_seconds: item.offset_seconds,
                confidence: item.confidence,
                aligned_votes: item.aligned_votes,
                query_landmarks,
                is_favorite: row.try_get::<i64, _>("is_favorite").unwrap_or(0) != 0,
                rating: row.try_get::<i64, _>("rating").unwrap_or(0).clamp(0, 10) as u8,
                lyrics_source_kind: row
                    .try_get::<String, _>("lyrics_source_kind")
                    .unwrap_or_else(|_| "none".to_string()),
            });
        }
    }
    Ok(out)
}

fn current_rfc3339() -> String {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_else(|_| crate::core::db::now_text())
}
