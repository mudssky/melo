//! 媒体库仓储的持久化记录模型、统计摘要与扫描身份锚点结构体定义。

use crate::domain::library::query::{SortOrder, TrackSortBy};

/// 扫描后返回给调用方的歌曲摘要。
#[derive(Debug, Clone, sqlx::FromRow, serde::Serialize, serde::Deserialize, utoipa::ToSchema)]
pub struct SongRecord {
    /// 歌曲 ID。
    pub id: i64,
    /// 标题。
    pub title: String,
    /// 艺术家名（可能为空）。
    pub artist: Option<String>,
    /// 专辑名（可能为空）。
    #[serde(default)]
    pub album: Option<String>,
    /// 时长（秒）。
    pub duration_seconds: Option<f64>,
    /// 歌词文本。
    pub lyrics: Option<String>,
    /// 歌词来源类型。
    pub lyrics_source_kind: String,
    /// 是否加入「我喜欢的音乐」（纯 SQLite 持久化，与评分完全独立）。
    #[serde(default)]
    pub is_favorite: bool,
    /// 半星评分（`0..=10`，`0` 表示未评分，`1..=10` 对应 `0.5..=5.0` 星）。
    #[serde(default)]
    pub rating: u8,
    /// 加入时间（RFC3339；存量老曲库已由 migration 回填为文件修改时间）。
    #[serde(default)]
    pub added_at: String,
    /// 磁盘文件最后修改时间（Unix 秒时间戳）。
    #[serde(default)]
    pub file_mtime: i64,
    /// 相对曲库根路径（若已归属曲库根）。
    #[serde(default)]
    pub relative_path: Option<String>,
}

/// 视图级排序偏好持久化记录（保存在 SQLite `view_preferences` 表）。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, utoipa::ToSchema)]
pub struct ViewPreferenceRecord {
    /// 视图标识（如 `library`、`favorites`、`folders`、`playlist:VocaloidCN`）。
    pub view_key: String,
    /// 排序维度。
    pub sort_by: TrackSortBy,
    /// 排序方向。
    pub sort_order: SortOrder,
    /// 最近更新时间（RFC3339）。
    pub updated_at: String,
}

/// 单首歌曲的个人偏好状态（红心喜欢 + 半星评分，纯 SQLite 持久化）。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, utoipa::ToSchema)]
pub struct SongPreferenceRecord {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 是否红心喜欢。
    pub is_favorite: bool,
    /// 半星评分（`0..=10`，`0` 表示未评分）。
    pub rating: u8,
    /// 最近评分更新时间（RFC3339）。
    pub rated_at: Option<String>,
}

/// 艺术家摘要记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtistSummaryRecord {
    /// 艺术家 ID。
    pub id: i64,
    /// 艺术家名称。
    pub name: String,
    /// 艺人曲目总数。
    pub song_count: u64,
    /// 艺人名下专辑数。
    pub album_count: u64,
    /// 用于读取艺人代表封面的曲目 ID（优先选择已有封面记录的曲目）。
    pub cover_song_id: Option<i64>,
    /// 艺人曲目最近入库时间（RFC3339）。
    pub latest_added_at: Option<String>,
}

/// 单个艺术家详情（元信息 + 专辑列表 + 全部曲目列表）。
#[derive(Debug, Clone)]
pub struct ArtistDetailRecord {
    /// 艺术家摘要信息。
    pub artist: ArtistSummaryRecord,
    /// 该艺术家的专辑列表（按名称排序）。
    pub albums: Vec<AlbumSummaryRecord>,
    /// 该艺术家的全部曲目列表（按专辑/碟号/曲目号排序）。
    pub songs: Vec<SongRecord>,
}

/// 专辑摘要记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlbumSummaryRecord {
    /// 专辑 ID。
    pub id: i64,
    /// 专辑标题。
    pub title: String,
    /// 发行年份。
    pub year: Option<i32>,
    /// 专辑艺人（优先 `albums.album_artist_id`，缺失时回退首曲艺人）。
    pub artist: Option<String>,
    /// 专辑内曲目数。
    pub song_count: u64,
    /// 用于读取专辑真实封面的代表曲目 ID（优先选择已有封面记录的曲目）。
    pub cover_song_id: Option<i64>,
    /// 专辑内最新加入曲目的时间（RFC3339）。
    pub latest_added_at: Option<String>,
    /// 专辑内前 3 首曲目标题预览（按碟号/曲目号排序，供错落瀑布流视图零 N+1 展示）。
    pub preview_tracks: Vec<String>,
}

/// 单张专辑详情（元信息 + 按碟号/曲目号排序的曲目列表）。
#[derive(Debug, Clone)]
pub struct AlbumDetailRecord {
    /// 专辑摘要信息。
    pub album: AlbumSummaryRecord,
    /// 专辑内全部歌曲列表。
    pub songs: Vec<SongRecord>,
}

/// 曲库汇总统计记录。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LibraryStatsRecord {
    /// 歌曲总数。
    pub songs: u64,
    /// 艺术家总数。
    pub artists: u64,
    /// 专辑总数。
    pub albums: u64,
    /// 红心喜欢歌曲数。
    pub favorites: u64,
}

/// 构造曲目内容快照时所需的歌曲详情记录。
#[derive(Debug, Clone)]
pub struct TrackContentRecord {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 音频流稳定内容哈希（供桌面端离线缓存稳定键与跨搬迁统计归属）。
    pub audio_hash: Option<String>,
    /// 文件路径。
    pub path: String,
    /// 标题。
    pub title: String,
    /// 艺术家名。
    pub artist: Option<String>,
    /// 专辑名。
    pub album: Option<String>,
    /// 流派。
    pub genre: Option<String>,
    /// 曲目号。
    pub track_no: Option<u32>,
    /// 碟片号。
    pub disc_no: Option<u32>,
    /// 单曲发行年份（缺省回退专辑年份）。
    pub year: Option<i32>,
    /// 节拍速度（BPM）。
    pub bpm: Option<u32>,
    /// 语言。
    pub language: Option<String>,
    /// 主内容分组（`TIT1` / `GROUPING` / `©grp`）。
    pub grouping: Option<String>,
    /// 备注说明。
    pub comment: Option<String>,
    /// 作曲。
    pub composer: Option<String>,
    /// 作词。
    pub lyricist: Option<String>,
    /// 编曲。
    pub arranger: Option<String>,
    /// 是否合辑。
    pub compilation: bool,
    /// MusicBrainz 录音/曲目 UUID。
    pub musicbrainz_track_id: Option<String>,
    /// ISRC 国际标准录音代码。
    pub isrc: Option<String>,
    /// 是否存在尚未写回音频本体的基础元数据本地覆盖层。
    pub has_metadata_overlay: bool,
    /// 时长秒数。
    pub duration_seconds: Option<f64>,
    /// 原始歌词文本。
    pub lyrics: Option<String>,
    /// 歌词来源类型。
    pub lyrics_source_kind: String,
    /// 歌词来源路径（sidecar / overlay 时有值）。
    pub lyrics_source_path: Option<String>,
    /// 歌词格式。
    pub lyrics_format: Option<String>,
    /// 时间轴 JSON 缓存。
    pub timed_lines_json: Option<String>,
    /// 音频封装格式/扩展名（如 `flac`、`mp3`、`m4a`）。
    pub format: Option<String>,
    /// 音频码率（kbps）。
    pub bitrate: Option<u32>,
    /// 音频采样率（Hz）。
    pub sample_rate: Option<u32>,
    /// 文件修改时间戳。
    pub file_mtime: i64,
    /// 是否红心喜欢。
    pub is_favorite: bool,
    /// 半星评分（`0..=10`）。
    pub rating: u8,
    /// 最近评分时间。
    pub rated_at: Option<String>,
    /// 数据库更新时间文本。
    pub updated_at: String,
}

/// 封面引用记录。
#[derive(Debug, Clone)]
pub struct ArtworkRefRecord {
    /// 来源类型。
    pub source_kind: String,
    /// 来源路径。
    pub source_path: Option<String>,
    /// 缓存相对路径。
    pub cache_path: Option<String>,
    /// 内容哈希。
    pub hash: Option<String>,
    /// MIME。
    pub mime: Option<String>,
    /// 原始封面字节大小。
    pub byte_size: Option<i64>,
    /// 封面像素宽度。
    pub width: Option<i64>,
    /// 封面像素高度。
    pub height: Option<i64>,
}

/// 曲库根目录注册记录（运行态真源位于 SQLite `library_roots` 表）。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, utoipa::ToSchema)]
pub struct LibraryRootRecord {
    /// 根目录 ID。
    pub id: i64,
    /// 规范化后的目录路径。
    pub path: String,
    /// 可选展示名称。
    pub name: Option<String>,
    /// 单目录只读保护开关。
    pub read_only: bool,
    /// 是否参与全库扫描。
    pub enabled: bool,
    /// 是否由 `config.toml` 的 `[[library.roots]]` 声明式同步而来。
    pub from_config: bool,
    /// 是否启用目录级持续自动刮削（默认关闭，保护已整理主曲库）。
    #[serde(default)]
    pub auto_scrape_enabled: bool,
    /// 可选仅对开启后新入库曲目生效的时间分界线（RFC3339，`None` 表示作用于该目录全部待补全曲目）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_scrape_imported_after: Option<String>,
    /// 该目录下当前已索引歌曲数。
    pub song_count: u64,
    /// 最近一次扫描完成时间（RFC3339）。
    pub last_scanned_at: Option<String>,
    /// 最近一次扫描耗时（毫秒）。
    pub last_scan_duration_ms: Option<i64>,
    /// 最近一次扫描新增歌曲数。
    pub last_scan_added: u64,
    /// 最近一次扫描更新歌曲数。
    pub last_scan_updated: u64,
    /// 最近一次扫描增量跳过歌曲数。
    pub last_scan_skipped: u64,
    /// 最近一次扫描清理失效歌曲数。
    pub last_scan_pruned: u64,
    /// 最近一次扫描单曲失败数。
    pub last_scan_errors: u64,
    /// 最近一次扫描错误/告警摘要。
    pub last_scan_error_summary: Option<String>,
    /// 创建时间。
    pub created_at: String,
    /// 更新时间。
    pub updated_at: String,
}

/// 单首歌曲的文件指纹与稳定身份锚点（用于增量扫描跳过、回填与移动认亲）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SongFingerprint {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 数据库记录的文件字节大小。
    pub file_size: i64,
    /// 数据库记录的文件修改时间戳（秒）。
    pub file_mtime: i64,
    /// 音频和附属文件的复合指纹；迁移前的记录尚未计算。
    pub scan_fingerprint: Option<i64>,
    /// 归属曲库根目录 ID。
    pub root_id: Option<i64>,
    /// 相对根目录的 POSIX `/` 规范化路径。
    pub relative_path: Option<String>,
    /// 跳过标签头的音频本体快速指纹。
    pub audio_hash: Option<String>,
}

/// 写入或重定位歌曲时附带的稳定身份锚点。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SongIdentityAnchor {
    /// 归属曲库根目录 ID。
    pub root_id: Option<i64>,
    /// 相对根目录的 POSIX `/` 规范化路径。
    pub relative_path: Option<String>,
    /// 跳过标签头的音频本体快速指纹。
    pub audio_hash: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FileStats {
    pub size: i64,
    pub mtime: i64,
    pub fingerprint: i64,
}

/// 单次根目录扫描结束后的持久化统计更新。
#[derive(Debug, Clone, Default)]
pub struct RootScanStatsUpdate {
    /// 耗时（毫秒）。
    pub duration_ms: i64,
    /// 新增数。
    pub added: u64,
    /// 更新数。
    pub updated: u64,
    /// 增量跳过数。
    pub skipped: u64,
    /// 失效清理数。
    pub pruned: u64,
    /// 错误数。
    pub errors: u64,
    /// 简要错误或掉盘告警摘要。
    pub error_summary: Option<String>,
}
