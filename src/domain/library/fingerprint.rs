use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use rusty_chromaprint::{Configuration, FingerprintCompressor, Fingerprinter, match_fingerprints};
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

/// Chromaprint 采样窗口上限（秒，与 AcoustID / fpcalc 标准 120 秒一致）。
pub const MAX_FINGERPRINT_SECONDS: f64 = 120.0;

/// 有效声学指纹比对所需的最小子指纹数量（约 2.5 秒以上有效音频）。
const MIN_SUBFINGERPRINTS: usize = 20;

/// 22-bit 倒排桶掩码（4,194,304 桶，3,500 首曲库平均每桶仅 ~0.2 首，几乎消除随机撞桶）。
const INVERTED_KEY_MASK: u32 = 0x003F_FFFF;

/// 每首歌参与倒排桶建索引的最大连续子指纹数（约 33 秒连续窗口，兼顾召回率与百毫秒级速度）。
const MAX_INDEXED_SUBFINGERPRINTS: usize = 260;

/// 倒排桶高频过滤阈值（同一 22-bit 特征桶超过该曲目数时视为静音或公共片头噪声，跳过防退化）。
const MAX_BUCKET_POSTINGS: usize = 24;

/// 滑动窗口默认最大偏移（子指纹个数，约 ±5 秒，兼容 MP3 编码延迟与不同版本片头静音）。
const MAX_SLIDE_OFFSET: isize = 40;

/// 进程内声学查重边缓存的最低相似度底线（与前端滑块 75%~95% 下限对齐）。
const ACOUSTIC_CACHE_FLOOR: f64 = 0.75;

/// 查重默认相似度阈值（0.0..=1.0；0.90 可有效减少不同歌手翻唱/同伴奏误报）。
pub const DEFAULT_MIN_SIMILARITY: f64 = 0.90;

/// 单首音频计算出的 Chromaprint 声学指纹结果。
#[derive(Debug, Clone, PartialEq)]
pub struct ComputedFingerprint {
    /// 原始 32-bit 子指纹数组（用于本地高速汉明距离比对）。
    pub raw_subfingerprints: Vec<u32>,
    /// AcoustID 兼容 URL-safe base64 压缩指纹字符串（可直接用于 Phase 2 在线识曲或标签交换）。
    pub compressed_base64: String,
    /// 实际参与指纹计算的音频时长（秒）。
    pub duration_seconds: f64,
    /// Chromaprint 算法版本号（`Configuration::preset_test2` 对应 Algorithm 2，头字节 id=1）。
    pub algorithm_version: u8,
}

/// 曲库声学指纹覆盖率统计摘要。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct FingerprintCoverageSummary {
    /// 曲库总曲目数。
    pub total_songs: u64,
    /// 已拥有可用于本地查重的有效声学指纹曲目数（`fingerprint_raw IS NOT NULL`）。
    pub fingerprinted_songs: u64,
    /// 来自音频已有 `ACOUSTID_FINGERPRINT` 标签免费提取的数量。
    pub tag_source_songs: u64,
    /// 来自纯 Rust 本地解码计算的数量。
    pub computed_source_songs: u64,
    /// 尚未建立声学指纹的曲目数。
    pub missing_songs: u64,
    /// 原文件 `file_mtime` 已变化、建议增量重算的过期指纹数。
    pub stale_songs: u64,
    /// 已提取到 `ACOUSTID_ID` 标签的曲目数。
    pub acoustid_tagged_songs: u64,
}

/// 后台指纹计算任务状态枚举。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum FingerprintJobStatus {
    Idle,
    Running,
    Completed,
    Cancelled,
    Failed,
}

/// 后台声学指纹计算任务进度快照。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct FingerprintJobSnapshot {
    /// 本次任务 ID。
    pub job_id: String,
    /// 当前状态。
    pub status: FingerprintJobStatus,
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
    /// 成功计算并入库的曲目数。
    pub computed: u64,
    /// 跳过（无需计算或文件已消失）曲目数。
    pub skipped: u64,
    /// 计算失败曲目数。
    pub failed: u64,
    /// 当前正在处理的曲目标题。
    pub current_title: Option<String>,
    /// 最近一次失败原因（仅用于排查）。
    pub last_error: Option<String>,
}

/// 后台指纹计算任务启动选项。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct FingerprintComputeOptions {
    /// 是否强制重算已有指纹的曲目（默认 `false`，仅补算缺失与过期曲目）。
    #[serde(default)]
    pub force: bool,
    /// 仅计算指定曲库根目录下的曲目（可选）。
    #[serde(default)]
    pub root_id: Option<i64>,
    /// 最多处理的曲目数量（可选，便于分批或测试）。
    #[serde(default)]
    pub limit: Option<usize>,
}

/// 重复曲目命中来源类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum DuplicateMatchKind {
    /// 音频体哈希 `audio_hash` 完全一致（同源内容副本）。
    ExactHash,
    /// 音频标签带有相同的 `ACOUSTID_ID`。
    Acoustid,
    /// 纯声学指纹（Chromaprint）跨格式/跨码率匹配命中。
    Acoustic,
}

/// 重复曲目分组中的单首曲目明细（附带音质规格与推荐保留信息）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct DuplicateTrackItem {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 标题。
    pub title: String,
    /// 艺人名。
    pub artist: Option<String>,
    /// 专辑名。
    pub album: Option<String>,
    /// 磁盘绝对路径。
    pub path: String,
    /// 相对曲库根目录路径。
    pub relative_path: Option<String>,
    /// 所属曲库根目录 ID。
    pub root_id: Option<i64>,
    /// 所属曲库根目录名称。
    pub root_name: Option<String>,
    /// 该曲目所在曲库是否处于只读保护状态。
    pub read_only: bool,
    /// 音频格式（如 `flac`、`mp3`、`m4a`）。
    pub format: Option<String>,
    /// 码率（kbps）。
    pub bitrate: Option<i64>,
    /// 采样率（Hz）。
    pub sample_rate: Option<i64>,
    /// 位深（bit）。
    pub bit_depth: Option<i64>,
    /// 声道数。
    pub channels: Option<i64>,
    /// 时长（秒）。
    pub duration_seconds: Option<f64>,
    /// 文件体积（字节）。
    pub file_size: i64,
    /// 是否带有内嵌封面。
    pub has_embedded_artwork: bool,
    /// 是否带有歌词。
    pub has_lyrics: bool,
    /// 是否已收藏。
    pub is_favorite: bool,
    /// 半星评分（0..=10）。
    pub rating: i64,
    /// 有效播放次数。
    pub play_count: i64,
    /// 综合音质与完整度评分（越高越推荐保留）。
    pub quality_score: i64,
    /// 是否被系统标记为本组「推荐保留」版本。
    pub recommended_keep: bool,
    /// 推荐保留理由摘要（如 `FLAC 无损 · 940 kbps · 44.1kHz/16bit`）。
    pub keep_reason: String,
    /// 提取到的 AcoustID（若有）。
    pub acoustid_id: Option<String>,
    /// 声学指纹来源（`tag` / `computed` / `None`）。
    pub fingerprint_source: Option<String>,
}

/// 一组相互匹配的重复曲目。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct DuplicateGroup {
    /// 稳定分组标识（由组内升序 `song_id` 拼接）。
    pub group_id: String,
    /// 主要命中来源类型。
    pub match_kind: DuplicateMatchKind,
    /// 组内最高/代表相似度（`0.0..=1.0`，`exact_hash`/`acoustid` 为 `1.0`）。
    pub similarity: f64,
    /// 该组是否已被用户标记为「忽略 / 非重复」。
    pub dismissed: bool,
    /// 系统推荐保留的歌曲 ID。
    pub recommended_keep_song_id: i64,
    /// 组内所有重复曲目（按推荐保留与综合评分降序排列）。
    pub tracks: Vec<DuplicateTrackItem>,
}

/// 跨格式查重报告响应。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct DuplicatesReport {
    /// 重复分组总数。
    pub total_groups: usize,
    /// 涉及重复曲目总数。
    pub total_duplicate_tracks: usize,
    /// `exact_hash` 分组数。
    pub exact_hash_groups: usize,
    /// `acoustid` 分组数。
    pub acoustid_groups: usize,
    /// `acoustic` 跨格式声学指纹分组数。
    pub acoustic_groups: usize,
    /// 当前已持久化的忽略配对总数。
    pub dismissed_pairs_count: usize,
    /// 本次查重使用的最低相似度阈值。
    pub min_similarity: f64,
    /// 所有重复曲目分组。
    pub groups: Vec<DuplicateGroup>,
}

/// 安全归并并清理重复曲目请求体（仅在非只读模式下可用）。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ResolveDuplicateRequest {
    /// 决定保留的主曲目 ID（合并收藏、评分、歌单引用与听歌记录时的接收曲目）。
    pub keep_song_id: i64,
    /// 可选：本组中决定共同保留的全部曲目 ID 列表（可保留多首版本，如原专辑 + 精选集）。
    #[serde(default)]
    pub kept_song_ids: Vec<i64>,
    /// 需要移入隔离回收站的重复副本 ID 列表。
    pub remove_song_ids: Vec<i64>,
    /// 是否将副本的收藏、最高评分、静态歌单引用与听歌记录自动合并迁移到保留曲目（默认 `true`）。
    #[serde(default = "default_true")]
    pub merge_metadata: bool,
    /// 当共同保留了 2 首及以上版本时，是否自动将其两两记为「忽略 / 非重复」（默认 `true`）。
    #[serde(default = "default_true")]
    pub dismiss_kept_pairs: bool,
}

fn default_true() -> bool {
    true
}

/// 安全归并并清理重复曲目结果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct ResolveDuplicateResult {
    /// 保留主曲目 ID。
    pub keep_song_id: i64,
    /// 成功移入隔离回收站的副本数量。
    pub trashed_count: u64,
    /// 隔离回收站中的目标路径列表（支持人工找回恢复）。
    pub trash_paths: Vec<String>,
    /// 是否已向保留曲目合并了收藏状态。
    pub merged_favorites: bool,
    /// 合并后的保留曲目半星评分（0..=10）。
    pub merged_rating: i64,
    /// 重定向迁移的静态歌单条目数。
    pub moved_playlist_items: u64,
    /// 迁移的听歌事件流水条数。
    pub moved_play_events: u64,
    /// 因共同保留多首版本而自动写入的「非重复」配对数。
    pub dismissed_kept_pairs: u64,
}

/// 将原始 `u32` 子指纹数组编码为小端字节数组（用于 SQLite BLOB 紧凑持久化）。
///
/// # 参数
/// - `subfingerprints`：Chromaprint 原始 32-bit 子指纹切片
///
/// # 返回值
/// - `Vec<u8>`：小端字节序列（长度为 `subfingerprints.len() * 4`）
pub fn encode_raw_fingerprint(subfingerprints: &[u32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(subfingerprints.len() * 4);
    for &item in subfingerprints {
        bytes.extend_from_slice(&item.to_le_bytes());
    }
    bytes
}

/// 将 SQLite BLOB 中存储的小端字节数组还原为 `u32` 子指纹数组。
///
/// # 参数
/// - `bytes`：数据库读取出的原始字节
///
/// # 返回值
/// - `Vec<u32>`：还原后的 32-bit 子指纹数组
pub fn decode_raw_fingerprint(bytes: &[u8]) -> Vec<u32> {
    let (chunks, _) = bytes.as_chunks::<4>();
    chunks
        .iter()
        .map(|chunk| u32::from_le_bytes(*chunk))
        .collect()
}

/// 将 `u32` 子指纹数组压缩为 AcoustID 兼容的 URL-safe base64 字符串。
///
/// # 参数
/// - `subfingerprints`：Chromaprint 原始子指纹数组
///
/// # 返回值
/// - `String`：AcoustID 兼容压缩指纹字符串
pub fn compress_chromaprint_base64(subfingerprints: &[u32]) -> String {
    let config = Configuration::preset_test2();
    let compressed = FingerprintCompressor::from(&config).compress(subfingerprints);
    URL_SAFE_NO_PAD.encode(compressed)
}

/// 解压 AcoustID 兼容 base64 压缩指纹字符串（支持 URL-safe 与标准 base64、有无填充），
/// 以便音频标签中原本携带的 `ACOUSTID_FINGERPRINT` 无需解码即可直接参与本地跨格式查重。
///
/// Chromaprint 压缩格式结构：
/// - 4 字节头：`[algorithm_id, size_hi, size_mid, size_lo]`；
/// - 3-bit packed `normal_bits`（每组以 `0` 结束一个子指纹的差分置位偏移，`7` 表示需要从 `exceptional_bits` 读取扩展偏移）；
/// - 5-bit packed `exceptional_bits`（紧随 `normal_bits` 字节边界之后）。
///
/// # 参数
/// - `encoded`：base64 编码的 Chromaprint 指纹字符串
///
/// # 返回值
/// - `Option<(u8, Vec<u32>)>`：解析成功返回 `(algorithm_version, raw_subfingerprints)`，非法数据返回 `None`
pub fn decompress_chromaprint_base64(encoded: &str) -> Option<(u8, Vec<u32>)> {
    let trimmed = encoded.trim();
    if trimmed.is_empty() {
        return None;
    }
    let bytes = URL_SAFE_NO_PAD
        .decode(trimmed)
        .or_else(|_| URL_SAFE.decode(trimmed))
        .or_else(|_| STANDARD_NO_PAD.decode(trimmed))
        .or_else(|_| STANDARD.decode(trimmed))
        .ok()?;
    decompress_chromaprint_bytes(&bytes)
}

/// 解压原始 Chromaprint 压缩字节流为 `(algorithm_version, Vec<u32>)`。
///
/// # 参数
/// - `bytes`：Chromaprint 压缩字节流
///
/// # 返回值
/// - `Option<(u8, Vec<u32>)>`：算法版本与还原后的 `u32` 子指纹数组
pub(crate) fn decompress_chromaprint_bytes(bytes: &[u8]) -> Option<(u8, Vec<u32>)> {
    if bytes.len() < 4 {
        return None;
    }
    let algorithm_id = bytes[0];
    let size = ((bytes[1] as usize) << 16) | ((bytes[2] as usize) << 8) | (bytes[3] as usize);
    if size == 0 || size > 100_000 {
        return None;
    }

    let payload = &bytes[4..];
    let mut normal_reader = PackedBitReader::new(payload, 3);
    let mut normal_values = Vec::with_capacity(size * 6);
    let mut found_items = 0usize;
    let mut exceptional_count = 0usize;

    while found_items < size {
        let val = normal_reader.read_next()?;
        normal_values.push(val);
        if val == 0 {
            found_items += 1;
        } else if val == 7 {
            exceptional_count += 1;
        }
    }

    let normal_bytes_consumed = (normal_values.len() * 3).div_ceil(8);
    if normal_bytes_consumed > payload.len() {
        return None;
    }

    let mut exceptional_reader = PackedBitReader::new(&payload[normal_bytes_consumed..], 5);
    let mut exceptional_values = Vec::with_capacity(exceptional_count);
    for _ in 0..exceptional_count {
        exceptional_values.push(exceptional_reader.read_next()?);
    }

    let mut out = Vec::with_capacity(size);
    let mut prev_subfp: u32 = 0;
    let mut cur_xor: u32 = 0;
    let mut last_bit_pos: u8 = 0;
    let mut exc_idx = 0usize;

    for val in normal_values {
        if val == 0 {
            let subfp = prev_subfp ^ cur_xor;
            out.push(subfp);
            prev_subfp = subfp;
            cur_xor = 0;
            last_bit_pos = 0;
            continue;
        }

        let delta = if val == 7 {
            let extra = *exceptional_values.get(exc_idx)?;
            exc_idx += 1;
            7u8.checked_add(extra)?
        } else {
            val
        };
        let bit_pos = last_bit_pos.checked_add(delta)?;
        if bit_pos == 0 || bit_pos > 32 {
            return None;
        }
        cur_xor |= 1u32 << (bit_pos - 1);
        last_bit_pos = bit_pos;
    }

    if out.len() != size {
        return None;
    }
    // algorithm_id 在 Chromaprint 协议中为 0-based（Algorithm2 => id=1）
    Some((algorithm_id.saturating_add(1), out))
}

/// 低位优先（LSB-first）按固定 bit 宽读取 Chromaprint 打包整数流的轻量读取器。
struct PackedBitReader<'a> {
    bytes: &'a [u8],
    bits: usize,
    bit_offset: usize,
}

impl<'a> PackedBitReader<'a> {
    fn new(bytes: &'a [u8], bits: usize) -> Self {
        Self {
            bytes,
            bits,
            bit_offset: 0,
        }
    }

    fn read_next(&mut self) -> Option<u8> {
        let total_bits = self.bytes.len() * 8;
        if self.bit_offset + self.bits > total_bits {
            return None;
        }
        let mut value = 0u8;
        for i in 0..self.bits {
            let pos = self.bit_offset + i;
            let byte = self.bytes[pos / 8];
            let bit = (byte >> (pos % 8)) & 1;
            value |= bit << i;
        }
        self.bit_offset += self.bits;
        Some(value)
    }
}

/// 使用纯 Rust `symphonia` 解码器 + `rusty-chromaprint` 计算本地音频文件的 Chromaprint 声学指纹。
///
/// 约束：
/// - 严格只读打开音频文件，绝不修改原文件；
/// - 仅解码前 120 秒音频（AcoustID 标准窗口），兼顾识别精度与大曲库批算速度；
/// - 自动兼容 FLAC / ALAC / AAC / MP3 / OGG / WAV / AIFF 等所有 `symphonia` 支持格式。
///
/// # 参数
/// - `path`：本地音频文件路径
///
/// # 返回值
/// - `MeloResult<ComputedFingerprint>`：计算完成的声学指纹（含原始数组与 AcoustID 压缩字符串）
pub fn compute_chromaprint_from_path(path: &Path) -> MeloResult<ComputedFingerprint> {
    let mut decoder = SymphoniaTrackDecoder::open(path)?;
    let spec = decoder.spec().clone();
    if spec.sample_rate == 0 || spec.channels == 0 {
        return Err(MeloError::Message(
            "invalid_audio_stream_spec_for_fingerprint".to_string(),
        ));
    }

    let config = Configuration::preset_test2();
    let mut fingerprinter = Fingerprinter::new(&config);
    fingerprinter
        .start(spec.sample_rate, u32::from(spec.channels))
        .map_err(|err| MeloError::Message(format!("chromaprint_start_failed: {err}")))?;

    let max_frames = (MAX_FINGERPRINT_SECONDS * f64::from(spec.sample_rate)) as u64;
    let channels = usize::from(spec.channels);
    let mut frames_fed: u64 = 0;
    let mut pcm_i16 = Vec::with_capacity(4096 * channels);

    while frames_fed < max_frames {
        let Some(packet_f32) = decoder.next_pcm_packet()? else {
            break;
        };
        if packet_f32.is_empty() {
            continue;
        }
        let packet_frames = (packet_f32.len() / channels) as u64;
        let remaining_frames = max_frames.saturating_sub(frames_fed);
        let take_frames = packet_frames.min(remaining_frames);
        let take_samples = (take_frames as usize) * channels;

        pcm_i16.clear();
        pcm_i16.extend(packet_f32[..take_samples].iter().map(|&sample| {
            let clamped = sample.clamp(-1.0, 1.0);
            (clamped * 32767.0).round() as i16
        }));

        fingerprinter.consume(&pcm_i16);
        frames_fed = frames_fed.saturating_add(take_frames);
    }

    fingerprinter.finish();
    let raw = fingerprinter.fingerprint().to_vec();
    if raw.is_empty() {
        return Err(MeloError::Message(
            "audio_too_short_for_chromaprint".to_string(),
        ));
    }

    let compressed_base64 = compress_chromaprint_base64(&raw);
    let computed_duration = frames_fed as f64 / f64::from(spec.sample_rate);
    let duration_seconds = spec
        .duration_seconds
        .filter(|d| *d > 0.0)
        .unwrap_or(computed_duration);

    Ok(ComputedFingerprint {
        raw_subfingerprints: raw,
        compressed_base64,
        duration_seconds,
        algorithm_version: config.id().saturating_add(1),
    })
}

/// 在指定对齐偏移下计算两条子指纹的位级相似度，支持 8 路展开累加与提前中止（Early Abort）。
#[inline]
fn similarity_at_offset(
    fp1: &[u32],
    fp2: &[u32],
    offset: isize,
    min_overlap: usize,
    min_similarity: f64,
) -> Option<f64> {
    let (start1, start2) = if offset >= 0 {
        (0usize, offset as usize)
    } else {
        ((-offset) as usize, 0usize)
    };
    if start1 >= fp1.len() || start2 >= fp2.len() {
        return None;
    }
    let overlap = (fp1.len() - start1).min(fp2.len() - start2);
    if overlap < min_overlap {
        return None;
    }

    let total_bits = (overlap as u64) * 32;
    let max_diff_bits = if min_similarity > 0.0 {
        ((1.0 - min_similarity) * total_bits as f64).floor() as u64
    } else {
        total_bits
    };

    let s1 = &fp1[start1..start1 + overlap];
    let s2 = &fp2[start2..start2 + overlap];
    let mut diff_bits: u64 = 0;
    let mut i = 0usize;
    while i + 8 <= overlap {
        diff_bits += u64::from((s1[i] ^ s2[i]).count_ones())
            + u64::from((s1[i + 1] ^ s2[i + 1]).count_ones())
            + u64::from((s1[i + 2] ^ s2[i + 2]).count_ones())
            + u64::from((s1[i + 3] ^ s2[i + 3]).count_ones())
            + u64::from((s1[i + 4] ^ s2[i + 4]).count_ones())
            + u64::from((s1[i + 5] ^ s2[i + 5]).count_ones())
            + u64::from((s1[i + 6] ^ s2[i + 6]).count_ones())
            + u64::from((s1[i + 7] ^ s2[i + 7]).count_ones());
        if diff_bits > max_diff_bits {
            return None;
        }
        i += 8;
    }
    while i < overlap {
        diff_bits += u64::from((s1[i] ^ s2[i]).count_ones());
        i += 1;
    }
    if diff_bits > max_diff_bits {
        return None;
    }
    let sim = 1.0 - (diff_bits as f64 / total_bits as f64);
    Some((sim * 10_000.0).round() / 10_000.0)
}

/// 利用倒排桶投票得出的候选对齐偏移执行极速汉明距离精算（带提前中止）。
fn compute_fingerprint_similarity_with_hint(
    fp1: &[u32],
    fp2: &[u32],
    hint_offset: Option<isize>,
    min_similarity: f64,
) -> f64 {
    let min_len = fp1.len().min(fp2.len());
    if min_len < MIN_SUBFINGERPRINTS {
        return 0.0;
    }

    let min_overlap = ((min_len as f64) * 0.6)
        .ceil()
        .max(MIN_SUBFINGERPRINTS as f64) as usize;
    let min_overlap = min_overlap.min(min_len);
    let mut best = 0.0f64;

    if let Some(hint) = hint_offset {
        for jitter in -3isize..=3 {
            let floor = best.max(min_similarity);
            if let Some(sim) = similarity_at_offset(fp1, fp2, hint + jitter, min_overlap, floor)
                && sim > best
            {
                best = sim;
            }
        }
        if best >= min_similarity || min_len >= 80 {
            return best;
        }
    }

    for offset in -MAX_SLIDE_OFFSET..=MAX_SLIDE_OFFSET {
        let floor = best.max(min_similarity);
        if let Some(sim) = similarity_at_offset(fp1, fp2, offset, min_overlap, floor)
            && sim > best
        {
            best = sim;
        }
    }
    best
}

/// 计算两条 Chromaprint 原始子指纹在允许片头静音偏移下的最高位级相似度（`0.0..=1.0`）。
///
/// 算法：
/// 1. 优先在小范围滑动偏移（`±40` 子指纹 ≈ `±5s`）上以 8 路展开 + 提前中止精算；
/// 2. 若未达高相似且指纹长度支持，再补充 `rusty_chromaprint::match_fingerprints` 长偏移候选对齐；
/// 3. 返回最佳对齐下的位匹配率 `1.0 - hamming_bits / (overlap * 32)`。
///
/// # 参数
/// - `fp1`：第一条歌曲的原始子指纹数组
/// - `fp2`：第二条歌曲的原始子指纹数组
///
/// # 返回值
/// - `f64`：相似度（`0.0..=1.0`）
pub fn compute_fingerprint_similarity(fp1: &[u32], fp2: &[u32]) -> f64 {
    let min_len = fp1.len().min(fp2.len());
    if min_len < MIN_SUBFINGERPRINTS {
        return 0.0;
    }

    let min_overlap = ((min_len as f64) * 0.6).ceil() as usize;
    let min_overlap = min_overlap.max(MIN_SUBFINGERPRINTS).min(min_len);

    let mut best = 0.0f64;
    for offset in -MAX_SLIDE_OFFSET..=MAX_SLIDE_OFFSET {
        if let Some(sim) = similarity_at_offset(fp1, fp2, offset, min_overlap, best)
            && sim > best
        {
            best = sim;
        }
    }

    if best < 0.85 {
        let config = Configuration::preset_test2();
        if let Ok(segments) = match_fingerprints(fp1, fp2, &config) {
            for seg in segments.iter().take(6) {
                let base_offset = seg.offset2 as isize - seg.offset1 as isize;
                for jitter in -2..=2 {
                    let offset = base_offset + jitter;
                    if (-MAX_SLIDE_OFFSET..=MAX_SLIDE_OFFSET).contains(&offset) {
                        continue;
                    }
                    if let Some(sim) = similarity_at_offset(fp1, fp2, offset, min_overlap, best)
                        && sim > best
                    {
                        best = sim;
                    }
                }
            }
        }
    }

    best
}

/// 内部查重输入行（合并曲目元数据、音质规格与声学指纹）。
#[derive(Debug, Clone)]
pub(crate) struct DuplicateCandidateRow {
    pub song_id: i64,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub path: String,
    pub relative_path: Option<String>,
    pub root_id: Option<i64>,
    pub root_name: Option<String>,
    pub read_only: bool,
    pub format: Option<String>,
    pub bitrate: Option<i64>,
    pub sample_rate: Option<i64>,
    pub bit_depth: Option<i64>,
    pub channels: Option<i64>,
    pub duration_seconds: Option<f64>,
    pub file_size: i64,
    pub audio_hash: Option<String>,
    pub has_embedded_artwork: bool,
    pub has_lyrics: bool,
    pub is_favorite: bool,
    pub rating: i64,
    pub play_count: i64,
    pub acoustid_id: Option<String>,
    pub fingerprint_source: Option<String>,
    pub raw_subfingerprints: Option<Vec<u32>>,
}

/// 判断音频格式是否为无损格式。
fn is_lossless_format(format: Option<&str>) -> bool {
    matches!(
        format.map(|f| f.to_ascii_lowercase()).as_deref(),
        Some("flac" | "alac" | "wav" | "aiff" | "aif" | "ape" | "wv" | "dsf" | "dff")
    )
}

/// 判断音频文件名是否带有常见的整理冲突重命名后缀（如 beets / 同步盘生成的 `.1`、`.2`、`(1)`、` - Copy`、` - 副本`）。
///
/// 约束：避免误伤正常曲名中的版本号或编号（如 `2.0`、`Ver.1`、`Op.1`、`Pt.2`、`No.1`、`Vol.1`）。
///
/// # 参数
/// - `path`：音频文件路径或相对路径
///
/// # 返回值
/// - `bool`：命中冲突副本命名模式时返回 `true`
pub(crate) fn is_conflict_copy_filename(path: &str) -> bool {
    let Some(stem) = Path::new(path).file_stem().and_then(|s| s.to_str()) else {
        return false;
    };
    let trimmed = stem.trim();
    if trimmed.is_empty() {
        return false;
    }

    // 1. 整理脚本 / beets 冲突后缀：`<name>.1` / `<name>.2`（1..=3 位纯数字）
    if let Some((prefix, suffix)) = trimmed.rsplit_once('.')
        && !prefix.is_empty()
        && !suffix.is_empty()
        && suffix.len() <= 3
        && suffix.bytes().all(|b| b.is_ascii_digit())
    {
        // 排除 `2.0`、`1.5` 等小数/版本号，以及 `Ver.1` / `Op.1` / `Pt.2` / `No.1` 等正常缩写
        let prev_char = prefix.chars().last();
        if !prev_char.is_some_and(|c| c.is_ascii_digit()) {
            let last_token = prefix
                .rsplit(|c: char| !c.is_ascii_alphanumeric())
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            let is_benign_abbrev = matches!(
                last_token.as_str(),
                "v" | "ver"
                    | "version"
                    | "pt"
                    | "part"
                    | "vol"
                    | "no"
                    | "op"
                    | "ep"
                    | "ch"
                    | "cd"
                    | "disc"
                    | "disk"
                    | "rev"
            );
            if !is_benign_abbrev {
                return true;
            }
        }
    }

    // 2. 系统 / 下载器括号编号后缀：`<name> (1)`、`<name>(2)`、`<name>（1）`
    let paren_inner = trimmed
        .strip_suffix(')')
        .and_then(|s| s.rsplit_once('(').map(|(_, inner)| inner))
        .or_else(|| {
            trimmed
                .strip_suffix('）')
                .and_then(|s| s.rsplit_once('（').map(|(_, inner)| inner))
        });
    if let Some(inner) = paren_inner
        && !inner.is_empty()
        && inner.len() <= 3
        && inner.bytes().all(|b| b.is_ascii_digit())
    {
        return true;
    }

    // 3. 明确复制/副本后缀：` - Copy`、` - 副本`、`_copy`
    let lower = trimmed.to_ascii_lowercase();
    if lower.ends_with(" - copy")
        || lower.ends_with("_copy")
        || lower.ends_with(" copy")
        || trimmed.ends_with(" - 副本")
        || trimmed.ends_with(" 副本")
        || trimmed.ends_with("_副本")
    {
        return true;
    }

    false
}

/// 计算单首曲目的综合音质与元数据完整度评分，并生成人类可读推荐理由。
///
/// 排序原则：无损格式 > 采样率/位深/码率 > 规范非冲突文件名（`.1`/`(1)`/`副本` 降权）> 内嵌封面与歌词完整度 > 个人收藏与星级 > 播放次数。
///
/// # 参数
/// - `row`：待评分曲目候选行
///
/// # 返回值
/// - `(i64, String)`：`(综合评分, 推荐理由描述)`
pub(crate) fn score_track_quality(row: &DuplicateCandidateRow) -> (i64, String) {
    let mut score: i64 = 0;
    let mut reasons = Vec::new();
    let fmt_upper = row
        .format
        .as_deref()
        .map(|s| s.to_ascii_uppercase())
        .unwrap_or_else(|| "AUDIO".to_string());

    let lossless = is_lossless_format(row.format.as_deref());
    if lossless {
        score += 1000;
        reasons.push(format!("{fmt_upper} 无损"));
    } else if matches!(
        row.format
            .as_deref()
            .map(|s| s.to_ascii_lowercase())
            .as_deref(),
        Some("m4a" | "aac" | "opus" | "ogg")
    ) {
        score += 300;
        reasons.push(fmt_upper.clone());
    } else {
        score += 200;
        reasons.push(fmt_upper.clone());
    }

    if let Some(br) = row.bitrate.filter(|&b| b > 0) {
        if lossless {
            score += br.min(2500) / 10;
        } else {
            score += br.min(512);
        }
        reasons.push(format!("{br} kbps"));
    }

    if let Some(sr) = row.sample_rate.filter(|&s| s > 0) {
        score += (sr / 1000).min(384) * 2;
        let khz = (sr as f64) / 1000.0;
        if let Some(bd) = row.bit_depth.filter(|&b| b > 0) {
            score += bd.min(32) * 5;
            reasons.push(format!("{khz:.1}kHz/{bd}bit"));
        } else {
            reasons.push(format!("{khz:.1}kHz"));
        }
    } else if let Some(bd) = row.bit_depth.filter(|&b| b > 0) {
        score += bd.min(32) * 5;
        reasons.push(format!("{bd}bit"));
    }

    // 文件体积作为微弱加权（同规格下更大往往保留了完整头/封面或更少截断）
    score += (row.file_size / (2 * 1024 * 1024)).min(30);

    match (row.has_embedded_artwork, row.has_lyrics) {
        (true, true) => {
            score += 70;
            reasons.push("含封面与歌词".to_string());
        }
        (true, false) => {
            score += 40;
            reasons.push("含封面".to_string());
        }
        (false, true) => {
            score += 30;
            reasons.push("含歌词".to_string());
        }
        (false, false) => {}
    }

    if row.is_favorite {
        score += 80;
        reasons.push("已收藏".to_string());
    }
    if row.rating > 0 {
        score += row.rating * 15;
    }
    score += row.play_count.min(50);

    // 冲突重命名副本（如 `.1`、`(1)`、` - Copy`、` - 副本`）显著降权，
    // 保证同规格重复时优先推荐保留规范命名的主文件，而不影响无损压倒有损的音质优先级
    let path_for_check = row.relative_path.as_deref().unwrap_or(row.path.as_str());
    if is_conflict_copy_filename(path_for_check) {
        score -= 200;
        reasons.push("疑似冲突副本命名".to_string());
    }

    (score, reasons.join(" · "))
}

/// 判断两首曲目时长是否在允许查重窗口内（防止短版 TV Size 与完整版误判）。
fn durations_compatible(a: Option<f64>, b: Option<f64>) -> bool {
    match (a, b) {
        (Some(da), Some(db)) if da > 0.0 && db > 0.0 => {
            let min_d = da.min(db);
            let tolerance = (min_d * 0.12).max(12.0);
            (da - db).abs() <= tolerance
        }
        _ => true,
    }
}

/// 简单并查集（Union-Find），用于将两两命中的重复边聚合成重复曲目分组。
struct DisjointSet {
    parent: Vec<usize>,
}

impl DisjointSet {
    fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
        }
    }

    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }

    fn union(&mut self, a: usize, b: usize) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra != rb {
            if ra < rb {
                self.parent[rb] = ra;
            } else {
                self.parent[ra] = rb;
            }
        }
    }
}

/// 计算 3 组互补 22-bit LSH 倒排桶键：
/// - Band 0：保留 `[0..22)`（容忍高 10 bit 翻转）；
/// - Band 1：保留循环右移 11 位后的低 22 bit（容忍 `[1..11)` 翻转）；
/// - Band 2：拼接 `[0..11)` 与 `[16..27)`（容忍相隔 16 bit 的双窗口 `[11..16)` + `[27..32)` 同步翻转）。
#[inline]
fn extract_band_key22(subfp: u32, band: usize) -> u32 {
    match band {
        0 => subfp & INVERTED_KEY_MASK,
        1 => subfp.rotate_right(11) & INVERTED_KEY_MASK,
        _ => (subfp & 0x07FF) | (((subfp >> 16) & 0x07FF) << 11),
    }
}

/// 22-bit × 3 互补频带全连续 `Vec<u64>` 排序倒排索引 + 桶内时长预筛 + 偏移众数投票 + 提前中止精算。
///
/// 全程零 `HashMap` 碎片分配：
/// - 桶空间 4,194,304（较旧 14-bit 扩大 256×），3,500 首曲库平均每桶仅 ~0.2 首；
/// - 桶内直接过滤时长不兼容曲目对，候选碰撞压缩至极小 `Vec<u64>` 并原地排序聚类；
/// - 从碰撞对直接得出主导偏移差 `pos_b - pos_a`，精算阶段仅检查 7 个邻近偏移并带 8 路提前中止。
fn compute_acoustic_edges_fast(
    candidates: &[DuplicateCandidateRow],
    existing_edges: &HashMap<(usize, usize), (DuplicateMatchKind, f64)>,
    min_similarity: f64,
) -> Vec<(usize, usize, f64)> {
    let mut fp_indices = Vec::new();
    let mut total_samples = 0usize;
    for (idx, row) in candidates.iter().enumerate() {
        let Some(fp) = row.raw_subfingerprints.as_deref() else {
            continue;
        };
        if fp.len() < MIN_SUBFINGERPRINTS {
            continue;
        }
        fp_indices.push(idx);
        let start = if fp.len() > 60 { 10 } else { 0 };
        let count = fp
            .len()
            .saturating_sub(start)
            .min(MAX_INDEXED_SUBFINGERPRINTS);
        total_samples += count;
    }

    if fp_indices.len() < 2 {
        return Vec::new();
    }

    // postings u64: [key22 (22 bits) << 40] | [song_idx (24 bits) << 16] | [pos (16 bits)]
    // pair_hits u64: [a_idx (24 bits) << 40] | [b_idx (24 bits) << 16] | [delta_biased (16 bits)]
    let mut postings = Vec::<u64>::with_capacity(total_samples);
    let mut pair_hits = Vec::<u64>::with_capacity(total_samples / 4);
    let mut run_songs = Vec::<(usize, u16)>::with_capacity(MAX_BUCKET_POSTINGS + 2);

    for band in 0..3usize {
        postings.clear();
        for &idx in &fp_indices {
            let Some(fp) = candidates[idx].raw_subfingerprints.as_deref() else {
                continue;
            };
            let start = if fp.len() > 60 { 10 } else { 0 };
            let end = (start + MAX_INDEXED_SUBFINGERPRINTS).min(fp.len());
            let idx_bits = (idx as u64) << 16;
            for (pos, &subfp) in fp.iter().enumerate().take(end).skip(start) {
                let key = u64::from(extract_band_key22(subfp, band));
                postings.push((key << 40) | idx_bits | (pos as u64));
            }
        }

        postings.sort_unstable();

        let mut i = 0usize;
        while i < postings.len() {
            let key = postings[i] >> 40;
            let mut j = i + 1;
            while j < postings.len() && (postings[j] >> 40) == key {
                j += 1;
            }

            if j - i >= 2 {
                run_songs.clear();
                let mut prev_song = usize::MAX;
                let mut overflow = false;
                for &packed in &postings[i..j] {
                    let song_idx = ((packed >> 16) & 0x00FF_FFFF) as usize;
                    if song_idx == prev_song {
                        continue;
                    }
                    prev_song = song_idx;
                    if run_songs.len() >= MAX_BUCKET_POSTINGS {
                        overflow = true;
                        break;
                    }
                    let pos = (packed & 0xFFFF) as u16;
                    run_songs.push((song_idx, pos));
                }

                if !overflow && run_songs.len() >= 2 {
                    for a_i in 0..run_songs.len() {
                        let (a, pos_a) = run_songs[a_i];
                        let dur_a = candidates[a].duration_seconds;
                        let a_bits = (a as u64) << 40;
                        for &(b, pos_b) in &run_songs[(a_i + 1)..] {
                            // run_songs 因按 song_idx 排序已保证 a < b
                            if !durations_compatible(dur_a, candidates[b].duration_seconds) {
                                continue;
                            }
                            if !existing_edges.is_empty() && existing_edges.contains_key(&(a, b)) {
                                continue;
                            }
                            let delta = pos_b as i32 - pos_a as i32;
                            if delta.abs() > 30_000 {
                                continue;
                            }
                            let delta_biased = (delta + 32_768) as u64;
                            pair_hits.push(a_bits | ((b as u64) << 16) | delta_biased);
                        }
                    }
                }
            }

            i = j;
        }
    }

    pair_hits.sort_unstable();

    let mut out = Vec::new();
    let mut verified_pairs = HashSet::new();

    let mut p = 0usize;
    while p < pair_hits.len() {
        let pair_key = pair_hits[p] >> 16;
        let mut q = p + 1;
        while q < pair_hits.len() && (pair_hits[q] >> 16) == pair_key {
            q += 1;
        }
        let hits = q - p;

        let idx_a = (pair_key >> 24) as usize;
        let idx_b = (pair_key & 0x00FF_FFFF) as usize;
        if let (Some(fp_a), Some(fp_b)) = (
            candidates[idx_a].raw_subfingerprints.as_deref(),
            candidates[idx_b].raw_subfingerprints.as_deref(),
        ) {
            let min_hits = if fp_a.len().min(fp_b.len()) < 80 {
                2
            } else {
                3
            };
            if hits >= min_hits {
                // 从已排序的 delta_biased 切片中找众数偏移（±1 容差），无需额外分配
                let mut best_delta = 0isize;
                let mut best_votes = 0usize;
                let mut cur = p;
                while cur < q {
                    let d0 = (pair_hits[cur] & 0xFFFF) as i32;
                    let mut end = cur + 1;
                    while end < q && ((pair_hits[end] & 0xFFFF) as i32) - d0 <= 1 {
                        end += 1;
                    }
                    let votes = end - cur;
                    if votes > best_votes {
                        best_votes = votes;
                        best_delta = (d0 - 32_768) as isize;
                    }
                    cur += 1;
                }

                // 要求至少有 2 次一致偏移命中（过滤随机不同位置的偶发碰撞）
                if best_votes >= 2 || fp_a.len().min(fp_b.len()) < 80 {
                    let sim = compute_fingerprint_similarity_with_hint(
                        fp_a,
                        fp_b,
                        Some(best_delta),
                        min_similarity,
                    );
                    if sim >= min_similarity {
                        out.push((idx_a, idx_b, sim));
                        verified_pairs.insert((idx_a, idx_b));
                    }
                }
            }
        }

        p = q;
    }

    // 极小曲库（<= 40 首）补充全对兜底，保障极端短/失真样本测试 100% 召回
    if fp_indices.len() <= 40 {
        for i in 0..fp_indices.len() {
            for j in (i + 1)..fp_indices.len() {
                let a = fp_indices[i];
                let b = fp_indices[j];
                if existing_edges.contains_key(&(a, b)) || verified_pairs.contains(&(a, b)) {
                    continue;
                }
                let row_a = &candidates[a];
                let row_b = &candidates[b];
                if !durations_compatible(row_a.duration_seconds, row_b.duration_seconds) {
                    continue;
                }
                if let (Some(fp_a), Some(fp_b)) = (
                    row_a.raw_subfingerprints.as_deref(),
                    row_b.raw_subfingerprints.as_deref(),
                ) {
                    let sim =
                        compute_fingerprint_similarity_with_hint(fp_a, fp_b, None, min_similarity);
                    if sim >= min_similarity {
                        out.push((a, b, sim));
                    }
                }
            }
        }
    }

    out
}

/// 进程内声学查重边缓存版本键（曲库或指纹发生任何变更时自动失效）。
#[derive(Debug, Clone, PartialEq, Eq)]
struct AcousticCacheVersion {
    total_songs: i64,
    fingerprinted_songs: i64,
    max_computed_at: Option<String>,
    max_song_updated_at: Option<String>,
}

/// 进程内缓存的声学查重候选边（仅缓存 `sim >= 0.75` 的少数高相似边，内存占用极低）。
#[derive(Debug, Clone)]
struct CachedAcousticEdges {
    version: AcousticCacheVersion,
    floor_similarity: f64,
    /// `(song_id_a, song_id_b, similarity)`（其中 `song_id_a < song_id_b`）。
    edges: Vec<(i64, i64, f64)>,
}

/// 基于已预计算（或缓存命中）的声学相似边与曲目元数据组装分组查重报告，跳过重复倒排桶计算。
fn assemble_duplicates_report_from_edges(
    candidates: &[DuplicateCandidateRow],
    dismissed_pairs: &HashSet<(i64, i64)>,
    cached_acoustic_edges: &[(i64, i64, f64)],
    min_similarity: f64,
    include_dismissed: bool,
    match_kind_filter: Option<DuplicateMatchKind>,
) -> DuplicatesReport {
    let clamped_threshold = min_similarity.clamp(0.70, 0.99);
    let n = candidates.len();
    if n < 2 {
        return DuplicatesReport {
            total_groups: 0,
            total_duplicate_tracks: 0,
            exact_hash_groups: 0,
            acoustid_groups: 0,
            acoustic_groups: 0,
            dismissed_pairs_count: dismissed_pairs.len(),
            min_similarity: clamped_threshold,
            groups: Vec::new(),
        };
    }

    let mut matched_edges: HashMap<(usize, usize), (DuplicateMatchKind, f64)> = HashMap::new();
    let mut id_to_idx: HashMap<i64, usize> = HashMap::with_capacity(n);
    for (idx, row) in candidates.iter().enumerate() {
        id_to_idx.insert(row.song_id, idx);
    }

    // 1. ExactHash
    let mut hash_buckets: HashMap<&str, Vec<usize>> = HashMap::new();
    for (idx, row) in candidates.iter().enumerate() {
        if let Some(hash) = row.audio_hash.as_deref().filter(|h| !h.is_empty()) {
            hash_buckets.entry(hash).or_default().push(idx);
        }
    }
    for indices in hash_buckets.values() {
        if indices.len() < 2 {
            continue;
        }
        let anchor = indices[0];
        for &other in &indices[1..] {
            let pair = if anchor < other {
                (anchor, other)
            } else {
                (other, anchor)
            };
            matched_edges.insert(pair, (DuplicateMatchKind::ExactHash, 1.0));
        }
    }

    // 2. AcoustID
    let mut acoustid_buckets: HashMap<&str, Vec<usize>> = HashMap::new();
    for (idx, row) in candidates.iter().enumerate() {
        if let Some(aid) = row.acoustid_id.as_deref().filter(|s| !s.is_empty()) {
            acoustid_buckets.entry(aid).or_default().push(idx);
        }
    }
    for indices in acoustid_buckets.values() {
        if indices.len() < 2 {
            continue;
        }
        let anchor = indices[0];
        for &other in &indices[1..] {
            let pair = if anchor < other {
                (anchor, other)
            } else {
                (other, anchor)
            };
            matched_edges
                .entry(pair)
                .or_insert((DuplicateMatchKind::Acoustid, 1.0));
        }
    }

    // 3. 复用缓存的声学相似边（按当前阈值过滤）
    for &(song_a, song_b, sim) in cached_acoustic_edges {
        if sim < clamped_threshold {
            continue;
        }
        if let (Some(&ia), Some(&ib)) = (id_to_idx.get(&song_a), id_to_idx.get(&song_b))
            && ia != ib
        {
            let pair = if ia < ib { (ia, ib) } else { (ib, ia) };
            matched_edges
                .entry(pair)
                .or_insert((DuplicateMatchKind::Acoustic, sim));
        }
    }

    build_groups_from_matched_edges(
        candidates,
        &matched_edges,
        dismissed_pairs,
        clamped_threshold,
        include_dismissed,
        match_kind_filter,
    )
}

/// 规范化一对曲目 ID 为 `(min_id, max_id)`。
pub fn canonical_pair(a: i64, b: i64) -> (i64, i64) {
    if a <= b { (a, b) } else { (b, a) }
}

/// 对候选曲目集执行「精确音频哈希 + 同 AcoustID + 倒排桶召回与滑动窗口声学指纹精算」三合一查重。
///
/// # 参数
/// - `candidates`：曲库候选曲目列表（附音质字段与原始子指纹）
/// - `dismissed_pairs`：用户已标记「忽略 / 非重复」的 `(song_id_a, song_id_b)` 集合
/// - `min_similarity`：声学指纹相似度阈值（`0.70..=0.99`，默认 `0.85`）
/// - `include_dismissed`：是否包含已忽略的重复组
/// - `match_kind_filter`：可选按命中类型过滤
///
/// # 返回值
/// - `DuplicatesReport`：完整分组查重报告
#[cfg(test)]
pub(crate) fn detect_duplicates_in_memory(
    candidates: &[DuplicateCandidateRow],
    dismissed_pairs: &HashSet<(i64, i64)>,
    min_similarity: f64,
    include_dismissed: bool,
    match_kind_filter: Option<DuplicateMatchKind>,
) -> DuplicatesReport {
    let clamped_threshold = min_similarity.clamp(0.70, 0.99);
    let n = candidates.len();
    if n < 2 {
        return DuplicatesReport {
            total_groups: 0,
            total_duplicate_tracks: 0,
            exact_hash_groups: 0,
            acoustid_groups: 0,
            acoustic_groups: 0,
            dismissed_pairs_count: dismissed_pairs.len(),
            min_similarity: clamped_threshold,
            groups: Vec::new(),
        };
    }

    // 记录已命中的边：(idx_a, idx_b) -> (DuplicateMatchKind, similarity)
    let mut matched_edges: HashMap<(usize, usize), (DuplicateMatchKind, f64)> = HashMap::new();

    // 1. 精确音频体哈希分组（ExactHash）
    let mut hash_buckets: HashMap<&str, Vec<usize>> = HashMap::new();
    for (idx, row) in candidates.iter().enumerate() {
        if let Some(hash) = row.audio_hash.as_deref().filter(|h| !h.is_empty()) {
            hash_buckets.entry(hash).or_default().push(idx);
        }
    }
    for indices in hash_buckets.values() {
        if indices.len() < 2 {
            continue;
        }
        let anchor = indices[0];
        for &other in &indices[1..] {
            let pair = if anchor < other {
                (anchor, other)
            } else {
                (other, anchor)
            };
            matched_edges.insert(pair, (DuplicateMatchKind::ExactHash, 1.0));
        }
    }

    // 2. 同 AcoustID 标签分组（Acoustid）
    let mut acoustid_buckets: HashMap<&str, Vec<usize>> = HashMap::new();
    for (idx, row) in candidates.iter().enumerate() {
        if let Some(aid) = row.acoustid_id.as_deref().filter(|s| !s.is_empty()) {
            acoustid_buckets.entry(aid).or_default().push(idx);
        }
    }
    for indices in acoustid_buckets.values() {
        if indices.len() < 2 {
            continue;
        }
        let anchor = indices[0];
        for &other in &indices[1..] {
            let pair = if anchor < other {
                (anchor, other)
            } else {
                (other, anchor)
            };
            matched_edges
                .entry(pair)
                .or_insert((DuplicateMatchKind::Acoustid, 1.0));
        }
    }

    // 3. 声学指纹 20-bit × 2 频带紧凑 u64 排序倒排索引 + 偏移投票 + 提前中止精算（Acoustic）
    let acoustic_edges = compute_acoustic_edges_fast(candidates, &matched_edges, clamped_threshold);
    for (idx_a, idx_b, sim) in acoustic_edges {
        matched_edges
            .entry((idx_a, idx_b))
            .or_insert((DuplicateMatchKind::Acoustic, sim));
    }

    build_groups_from_matched_edges(
        candidates,
        &matched_edges,
        dismissed_pairs,
        clamped_threshold,
        include_dismissed,
        match_kind_filter,
    )
}

/// 将已命中的重复边通过并查集聚合成排好序的 `DuplicatesReport`。
fn build_groups_from_matched_edges(
    candidates: &[DuplicateCandidateRow],
    matched_edges: &HashMap<(usize, usize), (DuplicateMatchKind, f64)>,
    dismissed_pairs: &HashSet<(i64, i64)>,
    clamped_threshold: f64,
    include_dismissed: bool,
    match_kind_filter: Option<DuplicateMatchKind>,
) -> DuplicatesReport {
    let n = candidates.len();
    // 4. 并查集聚合重复分组
    let mut dsu = DisjointSet::new(n);
    for &(a, b) in matched_edges.keys() {
        dsu.union(a, b);
    }

    let mut comp_members: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut involved = HashSet::new();
    for &(a, b) in matched_edges.keys() {
        involved.insert(a);
        involved.insert(b);
    }
    for idx in involved {
        let root = dsu.find(idx);
        comp_members.entry(root).or_default().push(idx);
    }

    let mut groups = Vec::new();
    let mut exact_hash_groups = 0usize;
    let mut acoustid_groups = 0usize;
    let mut acoustic_groups = 0usize;

    for mut members in comp_members.into_values() {
        if members.len() < 2 {
            continue;
        }
        members.sort_unstable();

        // 判断该组是否全部配对均已被用户标记忽略
        let mut all_dismissed = true;
        for i in 0..members.len() {
            for j in (i + 1)..members.len() {
                let pair = canonical_pair(
                    candidates[members[i]].song_id,
                    candidates[members[j]].song_id,
                );
                if !dismissed_pairs.contains(&pair) {
                    all_dismissed = false;
                    break;
                }
            }
            if !all_dismissed {
                break;
            }
        }
        if all_dismissed && !include_dismissed {
            continue;
        }

        // 决定组内主匹配类型与代表相似度
        let mut has_exact = false;
        let mut has_acoustid = false;
        let mut has_acoustic = false;
        let mut max_sim = 0.0f64;

        for i in 0..members.len() {
            for j in (i + 1)..members.len() {
                let pair = (members[i], members[j]);
                if let Some(&(kind, sim)) = matched_edges.get(&pair) {
                    match kind {
                        DuplicateMatchKind::ExactHash => has_exact = true,
                        DuplicateMatchKind::Acoustid => has_acoustid = true,
                        DuplicateMatchKind::Acoustic => has_acoustic = true,
                    }
                    if sim > max_sim {
                        max_sim = sim;
                    }
                }
            }
        }

        // 如果组内既有完全相同又有跨格式，优先以跨格式/最高辨识信号展示：
        // 若所有边都是 exact_hash => ExactHash；若存在 acoustic => Acoustic（更突出跨格式发现）；否则 Acoustid
        let match_kind = if has_acoustic {
            DuplicateMatchKind::Acoustic
        } else if has_exact {
            DuplicateMatchKind::ExactHash
        } else if has_acoustid {
            DuplicateMatchKind::Acoustid
        } else {
            DuplicateMatchKind::Acoustic
        };

        if let Some(filter) = match_kind_filter
            && filter != match_kind
        {
            continue;
        }

        match match_kind {
            DuplicateMatchKind::ExactHash => exact_hash_groups += 1,
            DuplicateMatchKind::Acoustid => acoustid_groups += 1,
            DuplicateMatchKind::Acoustic => acoustic_groups += 1,
        }

        let mut song_ids: Vec<i64> = members.iter().map(|&idx| candidates[idx].song_id).collect();
        song_ids.sort_unstable();
        let group_id = song_ids
            .iter()
            .map(i64::to_string)
            .collect::<Vec<_>>()
            .join("-");

        let mut tracks: Vec<DuplicateTrackItem> = members
            .iter()
            .map(|&idx| {
                let row = &candidates[idx];
                let (quality_score, keep_reason) = score_track_quality(row);
                DuplicateTrackItem {
                    song_id: row.song_id,
                    title: row.title.clone(),
                    artist: row.artist.clone(),
                    album: row.album.clone(),
                    path: row.path.clone(),
                    relative_path: row.relative_path.clone(),
                    root_id: row.root_id,
                    root_name: row.root_name.clone(),
                    read_only: row.read_only,
                    format: row.format.clone(),
                    bitrate: row.bitrate,
                    sample_rate: row.sample_rate,
                    bit_depth: row.bit_depth,
                    channels: row.channels,
                    duration_seconds: row.duration_seconds,
                    file_size: row.file_size,
                    has_embedded_artwork: row.has_embedded_artwork,
                    has_lyrics: row.has_lyrics,
                    is_favorite: row.is_favorite,
                    rating: row.rating,
                    play_count: row.play_count,
                    quality_score,
                    recommended_keep: false,
                    keep_reason,
                    acoustid_id: row.acoustid_id.clone(),
                    fingerprint_source: row.fingerprint_source.clone(),
                }
            })
            .collect();

        // 按综合评分降序 -> 非冲突副本优先 -> 文件体积降序 -> 路径更短规范优先 -> song_id 升序排列，首位为「推荐保留」
        tracks.sort_by(|a, b| {
            let a_copy = is_conflict_copy_filename(a.relative_path.as_deref().unwrap_or(&a.path));
            let b_copy = is_conflict_copy_filename(b.relative_path.as_deref().unwrap_or(&b.path));
            b.quality_score
                .cmp(&a.quality_score)
                .then_with(|| a_copy.cmp(&b_copy))
                .then_with(|| b.file_size.cmp(&a.file_size))
                .then_with(|| a.path.len().cmp(&b.path.len()))
                .then_with(|| a.song_id.cmp(&b.song_id))
        });
        let recommended_keep_song_id = tracks[0].song_id;
        tracks[0].recommended_keep = true;

        groups.push(DuplicateGroup {
            group_id,
            match_kind,
            similarity: if max_sim > 0.0 { max_sim } else { 1.0 },
            dismissed: all_dismissed,
            recommended_keep_song_id,
            tracks,
        });
    }

    // 重复组按「未忽略优先 -> 组内曲目数降序 -> 相似度降序 -> 标题升序」排序
    groups.sort_by(|a, b| {
        a.dismissed
            .cmp(&b.dismissed)
            .then_with(|| b.tracks.len().cmp(&a.tracks.len()))
            .then_with(|| {
                b.similarity
                    .partial_cmp(&a.similarity)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| {
                let ta = a.tracks.first().map(|t| t.title.as_str()).unwrap_or("");
                let tb = b.tracks.first().map(|t| t.title.as_str()).unwrap_or("");
                ta.cmp(tb)
            })
    });

    let total_duplicate_tracks = groups.iter().map(|g| g.tracks.len()).sum();

    DuplicatesReport {
        total_groups: groups.len(),
        total_duplicate_tracks,
        exact_hash_groups,
        acoustid_groups,
        acoustic_groups,
        dismissed_pairs_count: dismissed_pairs.len(),
        min_similarity: clamped_threshold,
        groups,
    }
}

/// 查询当前曲库声学指纹覆盖率统计摘要。
///
/// # 参数
/// - `settings`：全局配置
///
/// # 返回值
/// - `MeloResult<FingerprintCoverageSummary>`：声学指纹覆盖统计
pub async fn get_fingerprint_coverage(
    settings: &Settings,
) -> MeloResult<FingerprintCoverageSummary> {
    let pool = connect(settings).await?;
    get_fingerprint_coverage_with_pool(&pool).await
}

async fn get_fingerprint_coverage_with_pool(
    pool: &SqlitePool,
) -> MeloResult<FingerprintCoverageSummary> {
    let row = sqlx::query(
        "SELECT
            COUNT(s.id) AS total_songs,
            SUM(CASE WHEN sf.fingerprint_raw IS NOT NULL THEN 1 ELSE 0 END) AS fingerprinted_songs,
            SUM(CASE WHEN sf.fingerprint_raw IS NOT NULL AND sf.source = 'tag' THEN 1 ELSE 0 END) AS tag_source_songs,
            SUM(CASE WHEN sf.fingerprint_raw IS NOT NULL AND sf.source = 'computed' THEN 1 ELSE 0 END) AS computed_source_songs,
            SUM(CASE WHEN sf.fingerprint_raw IS NULL THEN 1 ELSE 0 END) AS missing_songs,
            SUM(CASE WHEN sf.fingerprint_raw IS NOT NULL AND sf.file_mtime != s.file_mtime THEN 1 ELSE 0 END) AS stale_songs,
            SUM(CASE WHEN sf.acoustid_id IS NOT NULL AND sf.acoustid_id != '' THEN 1 ELSE 0 END) AS acoustid_tagged_songs
         FROM songs s
         LEFT JOIN song_fingerprints sf ON sf.song_id = s.id",
    )
    .fetch_one(pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    Ok(FingerprintCoverageSummary {
        total_songs: row.get::<i64, _>("total_songs").max(0) as u64,
        fingerprinted_songs: row
            .get::<Option<i64>, _>("fingerprinted_songs")
            .unwrap_or(0)
            .max(0) as u64,
        tag_source_songs: row
            .get::<Option<i64>, _>("tag_source_songs")
            .unwrap_or(0)
            .max(0) as u64,
        computed_source_songs: row
            .get::<Option<i64>, _>("computed_source_songs")
            .unwrap_or(0)
            .max(0) as u64,
        missing_songs: row
            .get::<Option<i64>, _>("missing_songs")
            .unwrap_or(0)
            .max(0) as u64,
        stale_songs: row.get::<Option<i64>, _>("stale_songs").unwrap_or(0).max(0) as u64,
        acoustid_tagged_songs: row
            .get::<Option<i64>, _>("acoustid_tagged_songs")
            .unwrap_or(0)
            .max(0) as u64,
    })
}

/// 将从音频标签中免费提取的 `ACOUSTID_ID` / `ACOUSTID_FINGERPRINT` 写入 `song_fingerprints`。
///
/// 约束：不会覆盖已由本地精确计算且 `file_mtime` 匹配的 `computed` 原始指纹，仅补充缺失字段。
///
/// # 参数
/// - `tx`：正在进行的 SQLite 写入事务
/// - `song_id`：歌曲 ID
/// - `acoustid_id`：音频标签中的 `ACOUSTID_ID`
/// - `acoustid_fingerprint`：音频标签中的 `ACOUSTID_FINGERPRINT`
/// - `file_size`：文件大小
/// - `file_mtime`：文件修改时间戳
/// - `now`：当前 RFC3339 时间字符串
///
/// # 返回值
/// - `MeloResult<()>`：写入结果
pub(crate) async fn upsert_tag_fingerprint_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    song_id: i64,
    acoustid_id: Option<&str>,
    acoustid_fingerprint: Option<&str>,
    file_size: i64,
    file_mtime: i64,
    now: &str,
) -> MeloResult<()> {
    let clean_id = acoustid_id.map(str::trim).filter(|s| !s.is_empty());
    let clean_fp = acoustid_fingerprint
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if clean_id.is_none() && clean_fp.is_none() {
        return Ok(());
    }

    let (alg_ver, raw_blob) = match clean_fp.and_then(decompress_chromaprint_base64) {
        Some((ver, raw)) if !raw.is_empty() => (i64::from(ver), Some(encode_raw_fingerprint(&raw))),
        _ => (2i64, None),
    };

    sqlx::query(
        "INSERT INTO song_fingerprints (
            song_id, acoustid_id, fingerprint_text, fingerprint_raw,
            fingerprint_duration, algorithm_version, source,
            file_mtime, file_size, computed_at
         ) VALUES (?, ?, ?, ?, NULL, ?, 'tag', ?, ?, ?)
         ON CONFLICT(song_id) DO UPDATE SET
            acoustid_id = COALESCE(excluded.acoustid_id, song_fingerprints.acoustid_id),
            fingerprint_text = CASE
                WHEN song_fingerprints.source = 'computed' AND song_fingerprints.file_mtime = excluded.file_mtime
                THEN song_fingerprints.fingerprint_text
                ELSE COALESCE(excluded.fingerprint_text, song_fingerprints.fingerprint_text)
            END,
            fingerprint_raw = CASE
                WHEN song_fingerprints.source = 'computed' AND song_fingerprints.file_mtime = excluded.file_mtime
                THEN song_fingerprints.fingerprint_raw
                ELSE COALESCE(excluded.fingerprint_raw, song_fingerprints.fingerprint_raw)
            END,
            file_mtime = excluded.file_mtime,
            file_size = excluded.file_size,
            computed_at = excluded.computed_at",
    )
    .bind(song_id)
    .bind(clean_id)
    .bind(clean_fp)
    .bind(raw_blob)
    .bind(alg_ver)
    .bind(file_mtime)
    .bind(file_size)
    .bind(now)
    .execute(&mut **tx)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    Ok(())
}

/// 从音频已有标签极速提取出的声学指纹载荷。
struct ExtractedTagFingerprint {
    acoustid_id: Option<String>,
    compressed_base64: String,
    raw_subfingerprints: Vec<u32>,
    algorithm_version: u8,
}

/// 将批量扫描/补算阶段从音频标签极速提取出的 `ACOUSTID_FINGERPRINT` 持久化到 SQLite（`source = 'tag'`）。
async fn save_extracted_tag_fingerprint(
    pool: &SqlitePool,
    song_id: i64,
    extracted: &ExtractedTagFingerprint,
    file_mtime: i64,
    file_size: i64,
) -> MeloResult<()> {
    let now = crate::core::db::now_text();
    let raw_blob = encode_raw_fingerprint(&extracted.raw_subfingerprints);

    sqlx::query(
        "INSERT INTO song_fingerprints (
            song_id, acoustid_id, fingerprint_text, fingerprint_raw,
            fingerprint_duration, algorithm_version, source,
            file_mtime, file_size, computed_at
         ) VALUES (?, ?, ?, ?, NULL, ?, 'tag', ?, ?, ?)
         ON CONFLICT(song_id) DO UPDATE SET
            acoustid_id = COALESCE(excluded.acoustid_id, song_fingerprints.acoustid_id),
            fingerprint_text = excluded.fingerprint_text,
            fingerprint_raw = excluded.fingerprint_raw,
            algorithm_version = excluded.algorithm_version,
            source = 'tag',
            file_mtime = excluded.file_mtime,
            file_size = excluded.file_size,
            computed_at = excluded.computed_at",
    )
    .bind(song_id)
    .bind(extracted.acoustid_id.as_deref())
    .bind(&extracted.compressed_base64)
    .bind(raw_blob)
    .bind(i64::from(extracted.algorithm_version))
    .bind(file_mtime)
    .bind(file_size)
    .bind(&now)
    .execute(pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    Ok(())
}

/// 将纯 Rust 计算出的声学指纹持久化到 SQLite（保留或补全 `acoustid_id`）。
async fn save_computed_fingerprint(
    pool: &SqlitePool,
    song_id: i64,
    acoustid_id: Option<&str>,
    computed: &ComputedFingerprint,
    file_mtime: i64,
    file_size: i64,
) -> MeloResult<()> {
    let now = crate::core::db::now_text();
    let raw_blob = encode_raw_fingerprint(&computed.raw_subfingerprints);

    sqlx::query(
        "INSERT INTO song_fingerprints (
            song_id, acoustid_id, fingerprint_text, fingerprint_raw,
            fingerprint_duration, algorithm_version, source,
            file_mtime, file_size, computed_at
         ) VALUES (?, ?, ?, ?, ?, ?, 'computed', ?, ?, ?)
         ON CONFLICT(song_id) DO UPDATE SET
            acoustid_id = COALESCE(excluded.acoustid_id, song_fingerprints.acoustid_id),
            fingerprint_text = excluded.fingerprint_text,
            fingerprint_raw = excluded.fingerprint_raw,
            fingerprint_duration = excluded.fingerprint_duration,
            algorithm_version = excluded.algorithm_version,
            source = 'computed',
            file_mtime = excluded.file_mtime,
            file_size = excluded.file_size,
            computed_at = excluded.computed_at",
    )
    .bind(song_id)
    .bind(acoustid_id)
    .bind(&computed.compressed_base64)
    .bind(raw_blob)
    .bind(computed.duration_seconds)
    .bind(i64::from(computed.algorithm_version))
    .bind(file_mtime)
    .bind(file_size)
    .bind(&now)
    .execute(pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    Ok(())
}

/// 查询当前曲库与指纹表的轻量版本指纹，用于判断进程内声学查重边缓存是否仍然有效。
async fn query_acoustic_cache_version(pool: &SqlitePool) -> MeloResult<AcousticCacheVersion> {
    let song_row = sqlx::query("SELECT COUNT(*) AS cnt, MAX(updated_at) AS max_u FROM songs")
        .fetch_one(pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    let fp_row = sqlx::query(
        "SELECT COUNT(*) AS cnt, MAX(computed_at) AS max_c
         FROM song_fingerprints
         WHERE fingerprint_raw IS NOT NULL",
    )
    .fetch_one(pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    Ok(AcousticCacheVersion {
        total_songs: song_row.get("cnt"),
        fingerprinted_songs: fp_row.get("cnt"),
        max_computed_at: fp_row.get("max_c"),
        max_song_updated_at: song_row.get("max_u"),
    })
}

/// 加载查重所需的曲目元数据行；`load_raw_blobs = false` 时跳过 SQLite 中庞大的 `fingerprint_raw` BLOB 列。
async fn load_duplicate_candidate_rows(
    pool: &SqlitePool,
    default_read_only: bool,
    load_raw_blobs: bool,
) -> MeloResult<Vec<DuplicateCandidateRow>> {
    let sql = if load_raw_blobs {
        "SELECT
            s.id AS song_id,
            s.title,
            ar.name AS artist,
            al.title AS album,
            s.path,
            s.relative_path,
            s.root_id,
            lr.name AS root_name,
            COALESCE(lr.read_only, ?) AS read_only,
            s.format,
            s.bitrate,
            s.sample_rate,
            s.bit_depth,
            s.channels,
            s.duration_seconds,
            s.file_size,
            s.audio_hash,
            CASE WHEN EXISTS (
                SELECT 1 FROM artwork_refs aw
                WHERE aw.owner_kind = 'song' AND aw.owner_id = s.id AND aw.source_kind = 'embedded'
            ) THEN 1 ELSE 0 END AS has_embedded_artwork,
            CASE WHEN s.lyrics IS NOT NULL AND TRIM(s.lyrics) != '' THEN 1 ELSE 0 END AS has_lyrics,
            s.is_favorite,
            s.rating,
            COALESCE(pe.play_count, 0) AS play_count,
            sf.acoustid_id,
            sf.source AS fingerprint_source,
            sf.fingerprint_raw
         FROM songs s
         LEFT JOIN artists ar ON ar.id = s.artist_id
         LEFT JOIN albums al ON al.id = s.album_id
         LEFT JOIN library_roots lr ON lr.id = s.root_id
         LEFT JOIN song_fingerprints sf ON sf.song_id = s.id
         LEFT JOIN (
             SELECT song_id, COUNT(*) AS play_count
             FROM play_events
             WHERE effective_play = 1 AND song_id IS NOT NULL
             GROUP BY song_id
         ) pe ON pe.song_id = s.id
         ORDER BY s.id ASC"
    } else {
        "SELECT
            s.id AS song_id,
            s.title,
            ar.name AS artist,
            al.title AS album,
            s.path,
            s.relative_path,
            s.root_id,
            lr.name AS root_name,
            COALESCE(lr.read_only, ?) AS read_only,
            s.format,
            s.bitrate,
            s.sample_rate,
            s.bit_depth,
            s.channels,
            s.duration_seconds,
            s.file_size,
            s.audio_hash,
            CASE WHEN EXISTS (
                SELECT 1 FROM artwork_refs aw
                WHERE aw.owner_kind = 'song' AND aw.owner_id = s.id AND aw.source_kind = 'embedded'
            ) THEN 1 ELSE 0 END AS has_embedded_artwork,
            CASE WHEN s.lyrics IS NOT NULL AND TRIM(s.lyrics) != '' THEN 1 ELSE 0 END AS has_lyrics,
            s.is_favorite,
            s.rating,
            COALESCE(pe.play_count, 0) AS play_count,
            sf.acoustid_id,
            sf.source AS fingerprint_source,
            NULL AS fingerprint_raw
         FROM songs s
         LEFT JOIN artists ar ON ar.id = s.artist_id
         LEFT JOIN albums al ON al.id = s.album_id
         LEFT JOIN library_roots lr ON lr.id = s.root_id
         LEFT JOIN song_fingerprints sf ON sf.song_id = s.id
         LEFT JOIN (
             SELECT song_id, COUNT(*) AS play_count
             FROM play_events
             WHERE effective_play = 1 AND song_id IS NOT NULL
             GROUP BY song_id
         ) pe ON pe.song_id = s.id
         ORDER BY s.id ASC"
    };

    let rows = sqlx::query(sql)
        .bind(if default_read_only { 1i64 } else { 0i64 })
        .fetch_all(pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

    Ok(rows
        .into_iter()
        .map(|row| {
            let raw_blob: Option<Vec<u8>> = if load_raw_blobs {
                row.get("fingerprint_raw")
            } else {
                None
            };
            DuplicateCandidateRow {
                song_id: row.get("song_id"),
                title: row.get("title"),
                artist: row.get("artist"),
                album: row.get("album"),
                path: row.get("path"),
                relative_path: row.get("relative_path"),
                root_id: row.get("root_id"),
                root_name: row.get("root_name"),
                read_only: row.get::<i64, _>("read_only") != 0,
                format: row.get("format"),
                bitrate: row.get("bitrate"),
                sample_rate: row.get("sample_rate"),
                bit_depth: row.get("bit_depth"),
                channels: row.get("channels"),
                duration_seconds: row.get("duration_seconds"),
                file_size: row.get("file_size"),
                audio_hash: row.get("audio_hash"),
                has_embedded_artwork: row.get::<i64, _>("has_embedded_artwork") != 0,
                has_lyrics: row.get::<i64, _>("has_lyrics") != 0,
                is_favorite: row.get::<i64, _>("is_favorite") != 0,
                rating: row.get("rating"),
                play_count: row.get("play_count"),
                acoustid_id: row.get("acoustid_id"),
                fingerprint_source: row.get("fingerprint_source"),
                raw_subfingerprints: raw_blob.map(|b| decode_raw_fingerprint(&b)),
            }
        })
        .collect())
}

/// 执行曲库跨格式重复曲目检测并返回分组报告（无缓存直算版本，供 CLI/单测复用）。
///
/// # 参数
/// - `settings`：全局配置
/// - `min_similarity`：声学指纹相似度阈值（`0.70..=0.99`，默认 `0.90`）
/// - `include_dismissed`：是否包含用户已忽略的重复组
/// - `match_kind_filter`：可选按命中类型过滤
///
/// # 返回值
/// - `MeloResult<DuplicatesReport>`：分组重复曲目报告
pub async fn find_library_duplicates(
    settings: &Settings,
    min_similarity: f64,
    include_dismissed: bool,
    match_kind_filter: Option<DuplicateMatchKind>,
) -> MeloResult<DuplicatesReport> {
    find_library_duplicates_with_cache(
        settings,
        None,
        min_similarity,
        include_dismissed,
        match_kind_filter,
    )
    .await
}

/// 执行曲库跨格式查重并复用 `FingerprintManager` 中的进程内声学边缓存：
/// - 缓存命中时跳过 SQLite BLOB 读取与全库倒排桶计算，滑动阈值或切换筛选可在数毫秒内响应；
/// - 曲库歌曲或指纹表发生任何变更时缓存键自动失效并重算。
///
/// # 参数
/// - `settings`：全局配置
/// - `cache_manager`：可选的后台指纹管理器（挂载进程内声学边缓存）
/// - `min_similarity`：声学指纹相似度阈值（`0.70..=0.99`，默认 `0.90`）
/// - `include_dismissed`：是否包含用户已忽略的重复组
/// - `match_kind_filter`：可选按命中类型过滤
///
/// # 返回值
/// - `MeloResult<DuplicatesReport>`：分组重复曲目报告
pub async fn find_library_duplicates_with_cache(
    settings: &Settings,
    cache_manager: Option<&FingerprintManager>,
    min_similarity: f64,
    include_dismissed: bool,
    match_kind_filter: Option<DuplicateMatchKind>,
) -> MeloResult<DuplicatesReport> {
    let clamped_threshold = min_similarity.clamp(0.70, 0.99);
    let pool = connect(settings).await?;

    let dismissed_rows =
        sqlx::query_as::<_, (i64, i64)>("SELECT song_id_a, song_id_b FROM duplicate_dismissals")
            .fetch_all(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
    let dismissed_pairs: HashSet<(i64, i64)> = dismissed_rows
        .into_iter()
        .map(|(a, b)| canonical_pair(a, b))
        .collect();

    let version = if cache_manager.is_some() {
        Some(query_acoustic_cache_version(&pool).await?)
    } else {
        None
    };

    let repo = crate::domain::library::repository::LibraryRepository::new(settings.clone());
    let default_read_only = repo.effective_default_read_only_with_pool(&pool).await?;

    // 1. 尝试命中进程内声学边缓存（跳过 SQLite BLOB 读取与全库倒排索引）
    if let (Some(mgr), Some(ver)) = (cache_manager, version.as_ref())
        && let Some(cached_edges) = mgr.get_cached_acoustic_edges(ver, clamped_threshold)
    {
        let candidates = load_duplicate_candidate_rows(&pool, default_read_only, false).await?;
        let report = tokio::task::spawn_blocking(move || {
            assemble_duplicates_report_from_edges(
                &candidates,
                &dismissed_pairs,
                &cached_edges,
                clamped_threshold,
                include_dismissed,
                match_kind_filter,
            )
        })
        .await
        .map_err(|err| MeloError::Message(format!("duplicate_detection_join_failed: {err}")))?;
        return Ok(report);
    }

    // 2. 缓存未命中：全量读取 BLOB 并在 blocking 线程执行 22-bit 倒排索引精算，同时按缓存底线（0.75）写入缓存
    let candidates = load_duplicate_candidate_rows(&pool, default_read_only, true).await?;
    let compute_floor = if cache_manager.is_some() {
        clamped_threshold.min(ACOUSTIC_CACHE_FLOOR)
    } else {
        clamped_threshold
    };

    let (report, fresh_edges) = tokio::task::spawn_blocking(move || {
        // 先跑 20-bit 倒排索引得出 compute_floor 以上的所有声学边，顺手复用组装报告
        let empty_existing = HashMap::new();
        let idx_edges = compute_acoustic_edges_fast(&candidates, &empty_existing, compute_floor);
        let song_edges: Vec<(i64, i64, f64)> = idx_edges
            .into_iter()
            .map(|(ia, ib, sim)| {
                let (sa, sb) = canonical_pair(candidates[ia].song_id, candidates[ib].song_id);
                (sa, sb, sim)
            })
            .collect();
        let report = assemble_duplicates_report_from_edges(
            &candidates,
            &dismissed_pairs,
            &song_edges,
            clamped_threshold,
            include_dismissed,
            match_kind_filter,
        );
        (report, song_edges)
    })
    .await
    .map_err(|err| MeloError::Message(format!("duplicate_detection_join_failed: {err}")))?;

    if let (Some(mgr), Some(ver)) = (cache_manager, version) {
        mgr.store_cached_acoustic_edges(ver, compute_floor, fresh_edges);
    }

    Ok(report)
}

/// 将指定一组曲目两两标记为「忽略 / 非重复」（如 Live 版与录音室版），持久化到 SQLite。
///
/// # 参数
/// - `settings`：全局配置
/// - `song_ids`：需要互相忽略的曲目 ID 列表（至少 2 个）
/// - `reason`：可选忽略原因备注
///
/// # 返回值
/// - `MeloResult<u64>`：写入的配对数量
pub async fn dismiss_duplicate_group(
    settings: &Settings,
    song_ids: &[i64],
    reason: Option<&str>,
) -> MeloResult<u64> {
    let mut unique: Vec<i64> = song_ids.to_vec();
    unique.sort_unstable();
    unique.dedup();
    if unique.len() < 2 {
        return Err(MeloError::Message(
            "至少需要 2 首歌曲才能标记为非重复".to_string(),
        ));
    }

    let pool = connect(settings).await?;
    let now = crate::core::db::now_text();
    let clean_reason = reason.map(str::trim).filter(|s| !s.is_empty());
    let mut tx = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

    let mut count = 0u64;
    for i in 0..unique.len() {
        for j in (i + 1)..unique.len() {
            let (a, b) = canonical_pair(unique[i], unique[j]);
            sqlx::query(
                "INSERT INTO duplicate_dismissals (song_id_a, song_id_b, reason, created_at)
                 VALUES (?, ?, ?, ?)
                 ON CONFLICT(song_id_a, song_id_b) DO UPDATE SET
                    reason = COALESCE(excluded.reason, duplicate_dismissals.reason),
                    created_at = excluded.created_at",
            )
            .bind(a)
            .bind(b)
            .bind(clean_reason)
            .bind(&now)
            .execute(&mut *tx)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
            count += 1;
        }
    }

    tx.commit()
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    Ok(count)
}

/// 撤销指定一组曲目的「忽略 / 非重复」标记。
///
/// # 参数
/// - `settings`：全局配置
/// - `song_ids`：需要撤销忽略的曲目 ID 列表（至少 2 个）
///
/// # 返回值
/// - `MeloResult<u64>`：删除的忽略配对数量
pub async fn undismiss_duplicate_group(settings: &Settings, song_ids: &[i64]) -> MeloResult<u64> {
    let mut unique: Vec<i64> = song_ids.to_vec();
    unique.sort_unstable();
    unique.dedup();
    if unique.len() < 2 {
        return Err(MeloError::Message(
            "至少需要 2 首歌曲才能撤销忽略".to_string(),
        ));
    }

    let pool = connect(settings).await?;
    let mut tx = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

    let mut removed = 0u64;
    for i in 0..unique.len() {
        for j in (i + 1)..unique.len() {
            let (a, b) = canonical_pair(unique[i], unique[j]);
            let res = sqlx::query(
                "DELETE FROM duplicate_dismissals WHERE song_id_a = ? AND song_id_b = ?",
            )
            .bind(a)
            .bind(b)
            .execute(&mut *tx)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
            removed += res.rows_affected();
        }
    }

    tx.commit()
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    Ok(removed)
}

/// 非只读模式下安全清理重复副本：
/// 1. 严格校验待清理曲目所在曲库根非只读（只读直接拒绝，严守只读保护底线）；
/// 2. 绝不直接永久删除原文件，而是移动到 `<data_dir>/trash/duplicates/` 隔离回收站并落盘恢复元信息；
/// 3. 可选在 SQLite 事务内合并收藏、最高星级、静态歌单条目与听歌记录到保留曲目，避免删完歌单断链；
/// 4. 清理被移出副本的数据库索引行。
///
/// # 参数
/// - `settings`：全局配置
/// - `req`：保留曲目与待清理副本清单
///
/// # 返回值
/// - `MeloResult<ResolveDuplicateResult>`：清理与记录合并结果摘要
pub async fn resolve_duplicate_group(
    settings: &Settings,
    req: &ResolveDuplicateRequest,
) -> MeloResult<ResolveDuplicateResult> {
    // 汇总本组所有保留曲目（主保留曲目 + 可选多选共同保留曲目），严防误删任何已选保留项
    let mut kept_ids: Vec<i64> = req.kept_song_ids.clone();
    kept_ids.push(req.keep_song_id);
    kept_ids.sort_unstable();
    kept_ids.dedup();
    let kept_set: HashSet<i64> = kept_ids.iter().copied().collect();

    let mut remove_ids: Vec<i64> = req
        .remove_song_ids
        .iter()
        .copied()
        .filter(|id| !kept_set.contains(id))
        .collect();
    remove_ids.sort_unstable();
    remove_ids.dedup();

    if remove_ids.is_empty() {
        return Err(MeloError::Message(
            "请至少选择 1 首不同于保留版本的重复副本".to_string(),
        ));
    }

    let pool = connect(settings).await?;

    // 校验保留曲目存在
    let keep_row = sqlx::query(
        "SELECT id, path, title, is_favorite, rating, rated_at, audio_hash FROM songs WHERE id = ?",
    )
    .bind(req.keep_song_id)
    .fetch_optional(&pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?
    .ok_or_else(|| MeloError::Message(format!("保留曲目 #{} 不存在", req.keep_song_id)))?;

    let mut merged_fav = keep_row.get::<i64, _>("is_favorite") != 0;
    let mut merged_rating: i64 = keep_row.get("rating");
    let mut merged_rated_at: Option<String> = keep_row.get("rated_at");
    let keep_audio_hash: Option<String> = keep_row.get("audio_hash");

    // 预校验全部待移除曲目的存在性与只读保护状态
    struct TargetToTrash {
        song_id: i64,
        title: String,
        path: PathBuf,
        is_favorite: bool,
        rating: i64,
        rated_at: Option<String>,
    }

    let repo = crate::domain::library::repository::LibraryRepository::new(settings.clone());
    let default_read_only = repo.effective_default_read_only_with_pool(&pool).await?;

    let mut targets = Vec::with_capacity(remove_ids.len());
    for song_id in &remove_ids {
        let row = sqlx::query(
            "SELECT s.id, s.title, s.path, s.is_favorite, s.rating, s.rated_at,
                    COALESCE(lr.read_only, ?) AS read_only,
                    lr.name AS root_name
             FROM songs s
             LEFT JOIN library_roots lr ON lr.id = s.root_id
             WHERE s.id = ?",
        )
        .bind(if default_read_only { 1i64 } else { 0i64 })
        .bind(*song_id)
        .fetch_optional(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?
        .ok_or_else(|| MeloError::Message(format!("待清理曲目 #{song_id} 不存在")))?;

        let target_path = PathBuf::from(row.get::<String, _>("path"));
        let root_read_only = row.get::<i64, _>("read_only") != 0;
        let path_read_only = repo.resolve_path_read_only(&target_path).await?;
        if root_read_only || path_read_only {
            return Err(MeloError::LibraryReadOnly);
        }

        targets.push(TargetToTrash {
            song_id: row.get("id"),
            title: row.get("title"),
            path: target_path,
            is_favorite: row.get::<i64, _>("is_favorite") != 0,
            rating: row.get("rating"),
            rated_at: row.get("rated_at"),
        });
    }

    // 1. 先安全移动音频原文件至 Melo 数据目录隔离回收站（测试时自动隔离在临时目录内）
    let data_base_dir = settings
        .database
        .path
        .as_std_path()
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let trash_dir = data_base_dir.join("trash").join("duplicates");
    fs::create_dir_all(&trash_dir)
        .map_err(|err| MeloError::Message(format!("创建隔离回收站目录失败: {err}")))?;

    let stamp = chrono_safe_stamp();
    let mut trash_paths = Vec::with_capacity(targets.len());

    for target in &targets {
        if target.path.exists() {
            let file_name = target
                .path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("audio.bin");
            let safe_name: String = file_name
                .chars()
                .map(|c| if c == '/' || c == '\\' { '_' } else { c })
                .collect();
            let dest = trash_dir.join(format!("{stamp}_song{}_{safe_name}", target.song_id));
            move_file_safely(&target.path, &dest)?;

            // 同步写一份隔离恢复元信息 JSON，方便用户随时找回原路径
            let meta_path = dest.with_extension(format!(
                "{}.meta.json",
                dest.extension().and_then(|e| e.to_str()).unwrap_or("audio")
            ));
            let meta_json = serde_json::json!({
                "song_id": target.song_id,
                "title": target.title,
                "original_path": target.path.to_string_lossy(),
                "trash_path": dest.to_string_lossy(),
                "kept_song_id": req.keep_song_id,
                "trashed_at": crate::core::db::now_text(),
            });
            let _ = fs::write(
                &meta_path,
                serde_json::to_string_pretty(&meta_json).unwrap_or_default(),
            );
            trash_paths.push(dest.to_string_lossy().into_owned());
        }
    }

    // 2. 在 SQLite 事务中合并元数据记录并删除旧索引行
    let mut tx = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

    let mut moved_playlist_items = 0u64;
    let mut moved_play_events = 0u64;

    for target in &targets {
        if req.merge_metadata {
            if target.is_favorite {
                merged_fav = true;
            }
            if target.rating > merged_rating {
                merged_rating = target.rating;
                merged_rated_at = target.rated_at.clone().or(merged_rated_at);
            }

            // 合并静态歌单引用（避免同一歌单重复包含保留曲目）
            let entries = sqlx::query_as::<_, (i64, i64)>(
                "SELECT id, playlist_id FROM playlist_entries WHERE song_id = ?",
            )
            .bind(target.song_id)
            .fetch_all(&mut *tx)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

            for (entry_id, playlist_id) in entries {
                let already_exists = sqlx::query_scalar::<_, i64>(
                    "SELECT COUNT(*) FROM playlist_entries WHERE playlist_id = ? AND song_id = ?",
                )
                .bind(playlist_id)
                .bind(req.keep_song_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;

                if already_exists > 0 {
                    sqlx::query("DELETE FROM playlist_entries WHERE id = ?")
                        .bind(entry_id)
                        .execute(&mut *tx)
                        .await
                        .map_err(|err| MeloError::Message(err.to_string()))?;
                } else {
                    sqlx::query("UPDATE playlist_entries SET song_id = ? WHERE id = ?")
                        .bind(req.keep_song_id)
                        .bind(entry_id)
                        .execute(&mut *tx)
                        .await
                        .map_err(|err| MeloError::Message(err.to_string()))?;
                    moved_playlist_items += 1;
                }
            }

            // 迁移听歌事件流水
            let pe_res = sqlx::query(
                "UPDATE play_events
                 SET song_id = ?, audio_hash = COALESCE(?, audio_hash)
                 WHERE song_id = ?",
            )
            .bind(req.keep_song_id)
            .bind(&keep_audio_hash)
            .bind(target.song_id)
            .execute(&mut *tx)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
            moved_play_events += pe_res.rows_affected();

            // 合并最近播放记录（保留较新的播放时间）
            if let Some((played_at, source)) = sqlx::query_as::<_, (String, Option<String>)>(
                "SELECT played_at, source FROM play_history WHERE song_id = ?",
            )
            .bind(target.song_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?
            {
                let keep_played_at: Option<String> =
                    sqlx::query_scalar("SELECT played_at FROM play_history WHERE song_id = ?")
                        .bind(req.keep_song_id)
                        .fetch_optional(&mut *tx)
                        .await
                        .map_err(|err| MeloError::Message(err.to_string()))?;

                if keep_played_at
                    .as_deref()
                    .is_none_or(|k| played_at.as_str() > k)
                {
                    sqlx::query(
                        "INSERT INTO play_history (song_id, played_at, source)
                         VALUES (?, ?, ?)
                         ON CONFLICT(song_id) DO UPDATE SET
                            played_at = excluded.played_at,
                            source = COALESCE(excluded.source, play_history.source)",
                    )
                    .bind(req.keep_song_id)
                    .bind(&played_at)
                    .bind(&source)
                    .execute(&mut *tx)
                    .await
                    .map_err(|err| MeloError::Message(err.to_string()))?;
                }
            }
        }

        // 删除已移入回收站副本的曲目索引（触发级联清理 song_fingerprints / artwork_refs / duplicate_dismissals）
        sqlx::query("DELETE FROM songs WHERE id = ?")
            .bind(target.song_id)
            .execute(&mut *tx)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
    }

    let now = crate::core::db::now_text();
    if req.merge_metadata {
        sqlx::query(
            "UPDATE songs
             SET is_favorite = ?, rating = ?, rated_at = ?, updated_at = ?
             WHERE id = ?",
        )
        .bind(if merged_fav { 1i64 } else { 0i64 })
        .bind(merged_rating)
        .bind(&merged_rated_at)
        .bind(&now)
        .bind(req.keep_song_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    }

    // 若用户保留了 2 首及以上版本（如原专辑 + 精选集），自动将共同保留的曲目两两记入忽略表
    let mut dismissed_kept_pairs = 0u64;
    if req.dismiss_kept_pairs && kept_ids.len() >= 2 {
        for i in 0..kept_ids.len() {
            for j in (i + 1)..kept_ids.len() {
                let (a, b) = canonical_pair(kept_ids[i], kept_ids[j]);
                sqlx::query(
                    "INSERT INTO duplicate_dismissals (song_id_a, song_id_b, reason, created_at)
                     VALUES (?, ?, ?, ?)
                     ON CONFLICT(song_id_a, song_id_b) DO UPDATE SET
                        reason = excluded.reason,
                        created_at = excluded.created_at",
                )
                .bind(a)
                .bind(b)
                .bind("用户选择共同保留（多版本/多专辑）")
                .bind(&now)
                .execute(&mut *tx)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
                dismissed_kept_pairs += 1;
            }
        }
    }

    tx.commit()
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

    Ok(ResolveDuplicateResult {
        keep_song_id: req.keep_song_id,
        trashed_count: targets.len() as u64,
        trash_paths,
        merged_favorites: merged_fav,
        merged_rating,
        moved_playlist_items,
        moved_play_events,
        dismissed_kept_pairs,
    })
}

/// 生成文件安全时间戳（纯数字，避免冒号在 Windows/跨文件系统路径中非法）。
fn chrono_safe_stamp() -> String {
    let now = crate::core::db::now_text();
    now.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(15)
        .collect()
}

/// 安全移动文件：优先同卷原子 `rename`，跨文件系统时走 `copy -> 校验长度 -> remove`。
fn move_file_safely(src: &Path, dst: &Path) -> MeloResult<()> {
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(_) => {
            let src_len = fs::metadata(src)
                .map_err(|err| MeloError::Message(format!("读取源文件信息失败: {err}")))?
                .len();
            let copied = fs::copy(src, dst)
                .map_err(|err| MeloError::Message(format!("复制到隔离回收站失败: {err}")))?;
            if copied != src_len {
                let _ = fs::remove_file(dst);
                return Err(MeloError::Message(
                    "隔离回收站复制校验字节数不一致，已中止移出原文件".to_string(),
                ));
            }
            fs::remove_file(src)
                .map_err(|err| MeloError::Message(format!("移除源路径失败: {err}")))?;
            Ok(())
        }
    }
}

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

    fn get_cached_acoustic_edges(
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

    fn store_cached_acoustic_edges(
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
            let song_id: i64 = row.get("id");
            let title: String = row.get("title");
            let path = PathBuf::from(row.get::<String, _>("path"));
            let file_mtime: i64 = row.get("file_mtime");
            let file_size: i64 = row.get("file_size");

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
