//! 声学指纹与查重领域的常量、公开数据结构与内部共享模型。

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::core::util::default_true;

/// Chromaprint 采样窗口上限（秒，与 AcoustID / fpcalc 标准 120 秒一致）。
pub const MAX_FINGERPRINT_SECONDS: f64 = 120.0;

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

/// 进程内声学查重边缓存版本键（曲库或指纹发生任何变更时自动失效）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct AcousticCacheVersion {
    pub(super) total_songs: i64,
    pub(super) fingerprinted_songs: i64,
    pub(super) max_computed_at: Option<String>,
    pub(super) max_song_updated_at: Option<String>,
}

/// 进程内缓存的声学查重候选边（仅缓存 `sim >= 0.75` 的少数高相似边，内存占用极低）。
#[derive(Debug, Clone)]
pub(super) struct CachedAcousticEdges {
    pub(super) version: AcousticCacheVersion,
    pub(super) floor_similarity: f64,
    /// `(song_id_a, song_id_b, similarity)`（其中 `song_id_a < song_id_b`）。
    pub(super) edges: Vec<(i64, i64, f64)>,
}
