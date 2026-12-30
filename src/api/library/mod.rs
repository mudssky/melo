mod artwork;
mod fingerprint;
mod organize;
mod recognize;
mod roots;
mod sidecar;
mod tags;

pub use artwork::*;
pub use fingerprint::*;
pub use organize::*;
pub use recognize::*;
pub use roots::*;
pub use sidecar::*;
pub use tags::*;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::api::error::ApiError;
use crate::api::response::ApiResponse;
use crate::core::config::settings::MetadataSaveStrategy;
use crate::daemon::app::AppState;
use crate::domain::library::lyrics::{LyricsMatchSnippet, find_lyrics_match_snippet};
use crate::domain::library::query::{SortOrder, TrackSortBy};
use crate::domain::library::repository::{
    LibraryEditPolicy, LibraryRepository, UpdateLibraryEditPolicyInput, ViewPreferenceRecord,
};
use crate::domain::library::scanner::{ScanMode, ScanOptions};
use crate::domain::playlist::query::SmartQuery;

/// 默认分页大小。
const DEFAULT_LIMIT: u32 = 50;

/// 扫描请求体。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct LibraryScanRequest {
    /// 待扫描的根路径。
    pub path: String,
}

/// 扫描响应。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct LibraryScanResponse {
    /// 实际扫描的根路径。
    pub path: String,
    /// 扫描后库中的歌曲总数。
    pub song_count: usize,
}

/// 分页查询参数。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema, IntoParams)]
pub struct LibraryPageQuery {
    /// 返回条数上限。
    pub limit: Option<u32>,
    /// 跳过条数。
    pub offset: Option<u32>,
    /// 可选仅筛选红心喜欢的歌曲（`true` / `false`）。
    #[serde(default)]
    pub favorite: Option<bool>,
    /// 可选最低半星评分筛选（`0..=10`，如 `8` 表示 `>= 4.0★`、`9` 表示 `>= 4.5★`）。
    #[serde(default)]
    pub min_rating: Option<u8>,
    /// 可选排序字段（`default` / `added_at` / `file_mtime` / `title` / `artist` / `rating` / `duration` / `path`）。
    #[serde(default)]
    pub sort_by: Option<TrackSortBy>,
    /// 可选排序方向（`asc` / `desc`）。
    #[serde(default)]
    pub sort_order: Option<SortOrder>,
}

/// 搜索查询参数。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema, IntoParams)]
pub struct LibrarySearchQuery {
    /// SmartQuery 自由文本 / 字段过滤。
    pub query: String,
    /// 返回条数上限。
    pub limit: Option<u32>,
    /// 跳过条数。
    pub offset: Option<u32>,
    /// 可选叠加红心喜欢筛选。
    #[serde(default)]
    pub favorite: Option<bool>,
    /// 可选叠加最低半星评分筛选（`0..=10`）。
    #[serde(default)]
    pub min_rating: Option<u8>,
    /// 可选排序字段。
    #[serde(default)]
    pub sort_by: Option<TrackSortBy>,
    /// 可选排序方向。
    #[serde(default)]
    pub sort_order: Option<SortOrder>,
}

/// 最近播放查询参数。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema, IntoParams)]
pub struct LibraryRecentQuery {
    /// 返回条数上限（默认 50，最大 500）。
    pub limit: Option<u32>,
}

/// 最近播放单项。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct LibraryRecentItem {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 标题。
    pub title: String,
    /// 艺术家。
    pub artist: Option<String>,
    /// 专辑。
    pub album: Option<String>,
    /// 最近播放时间。
    pub played_at: String,
    /// 时长秒。
    pub duration_seconds: Option<f64>,
    /// 文件路径。
    pub path: String,
    /// 可选来源。
    pub source: Option<String>,
}

/// 最近播放列表响应。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct LibraryRecentResponse {
    /// 按 played_at 倒序的条目。
    pub items: Vec<LibraryRecentItem>,
}

/// 歌曲摘要。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct LibrarySongSummary {
    /// 歌曲 ID。
    pub id: i64,
    /// 标题。
    pub title: String,
    /// 艺术家名（可能为空）。
    pub artist: Option<String>,
    /// 专辑名（可能为空）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    /// 时长（秒）。
    pub duration_seconds: Option<f64>,
    /// 歌词来源类型。
    pub lyrics_source_kind: String,
    /// 是否加入「我喜欢的音乐」。
    #[serde(default)]
    pub is_favorite: bool,
    /// 半星评分（`0..=10`，`0` 表示未评分，`1..=10` 对应 `0.5..=5.0` 星）。
    #[serde(default)]
    pub rating: u8,
    /// 加入时间（RFC3339；存量老曲库已按文件修改时间回填）。
    #[serde(default)]
    pub added_at: String,
    /// 磁盘文件最后修改时间（Unix 秒时间戳）。
    #[serde(default)]
    pub file_mtime: i64,
    /// 相对曲库根路径（若已归属曲库根）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relative_path: Option<String>,
    /// 搜索命中歌词正文时的首句高亮片段与时间轴位置（仅搜索接口按需返回）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lyrics_match: Option<LyricsMatchSnippet>,
}

/// 更新视图排序偏好请求。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct UpdateViewPreferenceRequest {
    /// 排序维度。
    pub sort_by: TrackSortBy,
    /// 排序方向。
    pub sort_order: SortOrder,
}

/// 全部已保存视图排序偏好列表响应。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct ViewPreferencesResponse {
    /// 已保存的视图排序偏好列表。
    pub items: Vec<ViewPreferenceRecord>,
}

/// 歌曲详情。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct LibrarySongDetail {
    /// 歌曲 ID。
    pub id: i64,
    /// 音频流稳定内容哈希（供桌面端离线缓存稳定键与跨搬迁统计归属）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_hash: Option<String>,
    /// 标题。
    pub title: String,
    /// 艺术家名。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    /// 专辑名。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    /// 流派。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub genre: Option<String>,
    /// 曲目号。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track_no: Option<u32>,
    /// 碟片号。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disc_no: Option<u32>,
    /// 单曲发行年份（缺省回退专辑年份）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    /// 节拍速度（BPM）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bpm: Option<u32>,
    /// 歌词/音频语言。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// 主内容分组（`TIT1` / `GROUPING` / `©grp`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grouping: Option<String>,
    /// 备注说明。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    /// 作曲。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub composer: Option<String>,
    /// 作词。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lyricist: Option<String>,
    /// 编曲。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arranger: Option<String>,
    /// 是否属于合辑。
    #[serde(default)]
    pub compilation: bool,
    /// MusicBrainz 录音/曲目 UUID。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub musicbrainz_track_id: Option<String>,
    /// ISRC 国际标准录音代码。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isrc: Option<String>,
    /// 歌曲关联的自定义标签列表。
    #[serde(default)]
    pub tags: Vec<crate::domain::library::tags::TagSummary>,
    /// 歌曲关联的自定义 KV 灵活字段列表。
    #[serde(default)]
    pub custom_fields: Vec<crate::domain::library::tags::CustomFieldItem>,
    /// 基础元数据当前来源类型（`overlay` 或 `embedded`）。
    #[serde(default)]
    pub metadata_source_kind: String,
    /// 是否存在尚未写回音频本体的基础元数据本地覆盖层。
    #[serde(default)]
    pub has_metadata_overlay: bool,
    /// 该歌曲所在曲库当前是否处于只读保护状态。
    #[serde(default)]
    pub read_only: bool,
    /// 文件路径。
    pub path: String,
    /// 时长（秒）。
    pub duration_seconds: Option<f64>,
    /// 歌词原文。
    pub lyrics: Option<String>,
    /// 歌词来源类型。
    pub lyrics_source_kind: String,
    /// 源音频容器/编码格式（如 `flac` / `mp3` / `m4a`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    /// 源音频码率（kbps）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bitrate: Option<u32>,
    /// 源音频采样率（Hz）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample_rate: Option<u32>,
    /// 是否加入「我喜欢的音乐」。
    #[serde(default)]
    pub is_favorite: bool,
    /// 半星评分（`0..=10`，`0` 表示未评分）。
    #[serde(default)]
    pub rating: u8,
    /// 最近评分更新时间（RFC3339）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rated_at: Option<String>,
}

/// 更新单曲个人偏好请求（红心喜欢与半星评分完全独立，仅写入 SQLite）。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct UpdateSongPreferenceRequest {
    /// 可选设置红心喜欢开关。
    #[serde(default)]
    pub is_favorite: Option<bool>,
    /// 可选设置半星评分（`0..=10`，`0` 表示清除评分，`1..=10` 对应 `0.5..=5.0` 星）。
    #[serde(default)]
    pub rating: Option<u8>,
}

/// 单曲个人偏好响应。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct SongPreferenceResponse {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 当前是否红心喜欢。
    pub is_favorite: bool,
    /// 当前半星评分（`0..=10`）。
    pub rating: u8,
    /// 最近评分更新时间（RFC3339）。
    pub rated_at: Option<String>,
}

/// 分页歌曲列表。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct LibrarySongPage {
    /// 当前页条目。
    pub items: Vec<LibrarySongSummary>,
    /// 命中总数。
    pub total: usize,
    /// 实际 limit。
    pub limit: u32,
    /// 实际 offset。
    pub offset: u32,
}

/// 艺术家摘要。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct LibraryArtistItem {
    /// 艺术家 ID。
    pub id: i64,
    /// 名称。
    pub name: String,
    /// 该艺人名下曲目数。
    #[serde(default)]
    pub song_count: u64,
    /// 该艺人名下专辑数。
    #[serde(default)]
    pub album_count: u64,
    /// 代表封面曲目 ID（用于前端直接加载 `/api/library/songs/{id}/artwork`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_song_id: Option<i64>,
    /// 该艺人曲目最新加入时间（RFC3339）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_added_at: Option<String>,
}

/// 单个艺术家详情响应（元信息 + 专辑列表 + 全部曲目列表）。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct LibraryArtistDetailResponse {
    /// 艺术家 ID。
    pub id: i64,
    /// 名称。
    pub name: String,
    /// 曲目数。
    pub song_count: u64,
    /// 专辑数。
    pub album_count: u64,
    /// 代表封面曲目 ID。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_song_id: Option<i64>,
    /// 最新加入时间（RFC3339）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_added_at: Option<String>,
    /// 该艺人的专辑列表。
    pub albums: Vec<LibraryAlbumItem>,
    /// 该艺人的全部曲目清单。
    pub songs: Vec<LibrarySongSummary>,
}

/// 专辑摘要。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct LibraryAlbumItem {
    /// 专辑 ID。
    pub id: i64,
    /// 标题。
    pub title: String,
    /// 年份。
    pub year: Option<i32>,
    /// 专辑艺人（优先专辑艺人标签，缺失回退首曲艺人）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    /// 曲目数。
    #[serde(default)]
    pub song_count: u64,
    /// 代表封面曲目 ID（用于前端直接加载 `/api/library/songs/{id}/artwork`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_song_id: Option<i64>,
    /// 专辑内最新加入时间（RFC3339）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_added_at: Option<String>,
    /// 专辑内前 3 首代表曲目标题（供错落瀑布流视图零额外请求展示）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub preview_tracks: Vec<String>,
}

/// 单张专辑详情响应。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct LibraryAlbumDetailResponse {
    /// 专辑 ID。
    pub id: i64,
    /// 标题。
    pub title: String,
    /// 年份。
    pub year: Option<i32>,
    /// 专辑艺人。
    pub artist: Option<String>,
    /// 曲目数。
    pub song_count: u64,
    /// 代表封面曲目 ID。
    pub cover_song_id: Option<i64>,
    /// 专辑内最新加入时间（RFC3339）。
    pub latest_added_at: Option<String>,
    /// 按碟号/曲目号排好的曲目清单。
    pub songs: Vec<LibrarySongSummary>,
}

/// 库统计。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct LibraryStatsResponse {
    /// 歌曲数。
    pub songs: u64,
    /// 艺术家数。
    pub artists: u64,
    /// 专辑数。
    pub albums: u64,
    /// 红心喜欢歌曲数。
    #[serde(default)]
    pub favorites: u64,
}

/// 时间轴歌词行。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct TimedLyricLineResponse {
    /// 时间戳（秒）。
    pub timestamp_seconds: f64,
    /// 歌词文本。
    pub text: String,
}

/// 歌词响应。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct LibraryLyricsResponse {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 原始歌词文本（完整保留 TTML / YRC / QRC / ESLRC / LRC 逐字与行级时间轴，供逐字动效引擎直读）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw: Option<String>,
    /// 纯文本歌词（兼容字段，等同 plain）。
    pub lyrics: Option<String>,
    /// 纯文本歌词。
    pub plain: Option<String>,
    /// 时间轴歌词。
    pub timed: Vec<TimedLyricLineResponse>,
    /// 歌词来源类型（`sidecar` / `embedded` / `overlay` / `provider` / `none`）。
    pub lyrics_source_kind: String,
    /// 歌词格式扩展名（如 `ttml` / `yrc` / `qrc` / `eslrc` / `lrc` / `txt`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lyrics_format: Option<String>,
    /// 歌词来源文件路径（sidecar / overlay 时有值）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lyrics_source_path: Option<String>,
}

/// 歌曲基础元数据编辑请求（支持本地覆盖层 `overlay` 或原子写回音频本体 `embedded`，绝不修改磁盘路径）。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct UpdateSongTagsRequest {
    /// 歌曲标题。
    #[serde(default)]
    pub title: Option<String>,
    /// 艺人名。
    #[serde(default)]
    pub artist: Option<String>,
    /// 专辑名。
    #[serde(default)]
    pub album: Option<String>,
    /// 流派。
    #[serde(default)]
    pub genre: Option<String>,
    /// 曲目号。
    #[serde(default)]
    pub track_no: Option<u32>,
    /// 碟片号。
    #[serde(default)]
    pub disc_no: Option<u32>,
    /// 发行年份（传 `0` 清除）。
    #[serde(default)]
    pub year: Option<i32>,
    /// 节拍速度 BPM（传 `0` 清除）。
    #[serde(default)]
    pub bpm: Option<u32>,
    /// 歌词/音频语言（传空字符串清除）。
    #[serde(default)]
    pub language: Option<String>,
    /// 主内容分组（传空字符串清除）。
    #[serde(default)]
    pub grouping: Option<String>,
    /// 备注说明（传空字符串清除）。
    #[serde(default)]
    pub comment: Option<String>,
    /// 作曲（传空字符串清除）。
    #[serde(default)]
    pub composer: Option<String>,
    /// 作词（传空字符串清除）。
    #[serde(default)]
    pub lyricist: Option<String>,
    /// 编曲（传空字符串清除）。
    #[serde(default)]
    pub arranger: Option<String>,
    /// 是否属于合辑。
    #[serde(default)]
    pub compilation: Option<bool>,
    /// MusicBrainz 录音/曲目 UUID（传空字符串清除）。
    #[serde(default)]
    pub musicbrainz_track_id: Option<String>,
    /// ISRC 国际标准录音代码（传空字符串清除）。
    #[serde(default)]
    pub isrc: Option<String>,
    /// 歌词文本（支持带 `[mm:ss.xx]` 时间轴的 LRC 或纯文本）。
    #[serde(default)]
    pub lyrics: Option<String>,
    /// 可选单次保存策略覆盖：`overlay`（快速本地覆盖层）或 `embedded`（原子写回音频本体）；缺省读取持久化策略。
    #[serde(default)]
    pub strategy: Option<MetadataSaveStrategy>,
    /// 当策略为 `embedded` 且曲库只读时是否自动安全回落至本地覆盖层（默认 `true`）。
    #[serde(default)]
    pub allow_overlay_fallback: Option<bool>,
}

/// 歌曲基础元数据保存结果。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UpdateSongTagsResponse {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 生效后的标题。
    pub title: String,
    /// 生效后的艺人。
    pub artist: Option<String>,
    /// 生效后的专辑。
    pub album: Option<String>,
    /// 生效后的流派。
    pub genre: Option<String>,
    /// 生效后的曲目号。
    pub track_no: Option<u32>,
    /// 生效后的碟片号。
    pub disc_no: Option<u32>,
    /// 是否包含歌词。
    pub has_lyrics: bool,
    /// 歌词来源标识。
    pub lyrics_source_kind: String,
    /// 本次基础元数据实际落盘模式：`overlay` 或 `embedded`。
    #[serde(default)]
    pub storage_mode: String,
    /// 是否因只读曲库保护自动安全回落至本地覆盖层。
    #[serde(default)]
    pub used_overlay_fallback: bool,
}

/// 规范化分页参数。
///
/// # 参数
/// - `limit`：可选 limit
/// - `offset`：可选 offset
///
/// # 返回值
/// - `(u32, u32)`：规范化后的 (limit, offset)
fn normalize_page(limit: Option<u32>, offset: Option<u32>) -> (u32, u32) {
    let limit = limit.unwrap_or(DEFAULT_LIMIT).clamp(1, 500);
    let offset = offset.unwrap_or(0);
    (limit, offset)
}

/// 列表和搜索共享同一个 SQL 分页入口，摘要不装载歌词。
async fn song_page(
    state: &AppState,
    query: Option<&SmartQuery>,
    limit: u32,
    offset: u32,
    sort_by: TrackSortBy,
    sort_order: SortOrder,
) -> Result<Json<ApiResponse<LibrarySongPage>>, ApiError> {
    let (rows, total) = state
        .library
        .repository()
        .list_songs_page_sorted(query, limit, offset, sort_by, sort_order)
        .await?;

    // 仅当查询含显式 `lyrics:` 或自由文本词项时，按当前页批量提取命中歌词句段与时间戳。
    let match_terms: Vec<String> = query
        .map(|q| {
            let mut terms = q.lyrics.clone();
            terms.extend(q.free_text.iter().cloned());
            terms
        })
        .unwrap_or_default();
    let lyrics_sources = if !match_terms.is_empty() && !rows.is_empty() {
        let candidate_ids: Vec<i64> = rows
            .iter()
            .filter(|song| song.lyrics_source_kind != "none")
            .map(|song| song.id)
            .collect();
        state
            .library
            .repository()
            .load_lyrics_sources_for_songs(&candidate_ids)
            .await?
    } else {
        std::collections::HashMap::new()
    };

    let items = rows
        .into_iter()
        .map(|song| {
            let lyrics_match = lyrics_sources.get(&song.id).and_then(|(raw, timed)| {
                find_lyrics_match_snippet(raw.as_deref(), timed.as_deref(), &match_terms)
            });
            LibrarySongSummary {
                id: song.id,
                title: song.title,
                artist: song.artist,
                album: song.album,
                duration_seconds: song.duration_seconds,
                lyrics_source_kind: song.lyrics_source_kind,
                is_favorite: song.is_favorite,
                rating: song.rating,
                added_at: song.added_at,
                file_mtime: song.file_mtime,
                relative_path: song.relative_path,
                lyrics_match,
            }
        })
        .collect();
    Ok(Json(ApiResponse::ok(LibrarySongPage {
        items,
        total,
        limit,
        offset,
    })))
}

/// 触发媒体库扫描。
///
/// # 参数
/// - `state`：应用状态
/// - `request`：扫描请求
///
/// # 返回值
/// - `Result<Json<ApiResponse<LibraryScanResponse>>, ApiError>`：扫描结果
#[utoipa::path(
    post,
    path = "/api/library/scan",
    request_body = LibraryScanRequest,
    responses(
        (status = 400, description = "扫描目录无效"),
        (status = 409, description = "扫描冲突"),
        (status = 200, description = "扫描完成", body = crate::api::response::ApiResponse<LibraryScanResponse>)
    )
)]
pub async fn scan(
    State(state): State<AppState>,
    Json(request): Json<LibraryScanRequest>,
) -> Result<Json<ApiResponse<LibraryScanResponse>>, ApiError> {
    let path = request.path.trim();
    if path.is_empty() {
        return Err(ApiError::invalid_request("scan_path_empty"));
    }

    let root = std::path::PathBuf::from(path);
    if !root.is_dir() {
        return Err(ApiError::invalid_request("scan_path_not_directory"));
    }
    let concurrency = state
        .library
        .repository()
        .get_server_runtime_config()
        .await
        .map(|c| c.scan_concurrency)
        .unwrap_or(state.settings.library.scan_concurrency);
    let job = state
        .scan_manager
        .run_scan_and_wait(
            state.library.clone(),
            Some(state.runtime_tasks_store()),
            vec![root.clone()],
            ScanOptions {
                mode: ScanMode::Full,
                prune_missing: false,
                concurrency,
            },
        )
        .await?;
    job.ensure_success()?;
    let song_count = state.library.repository().library_stats().await?.songs as usize;
    Ok(Json(ApiResponse::ok(LibraryScanResponse {
        path: root.to_string_lossy().into_owned(),
        song_count,
    })))
}

/// 分页列出歌曲。
///
/// # 参数
/// - `state`：应用状态
/// - `query`：分页参数
///
/// # 返回值
/// - `Result<Json<ApiResponse<LibrarySongPage>>, ApiError>`：歌曲分页
#[utoipa::path(
    get,
    path = "/api/library/songs",
    params(LibraryPageQuery),
    responses(
        (status = 200, description = "歌曲分页列表", body = crate::api::response::ApiResponse<LibrarySongPage>)
    )
)]
pub async fn list_songs(
    State(state): State<AppState>,
    Query(query): Query<LibraryPageQuery>,
) -> Result<Json<ApiResponse<LibrarySongPage>>, ApiError> {
    if query.min_rating.is_some_and(|r| r > 10) {
        return Err(ApiError::invalid_request("invalid_min_rating"));
    }
    let (limit, offset) = normalize_page(query.limit, query.offset);
    let sort_by = query.sort_by.unwrap_or_default();
    let sort_order = query.sort_order.unwrap_or(match sort_by {
        TrackSortBy::AddedAt | TrackSortBy::FileMtime | TrackSortBy::Rating => SortOrder::Desc,
        _ => SortOrder::Asc,
    });
    if query.favorite.is_some() || query.min_rating.is_some() {
        let smart = SmartQuery {
            favorite: query.favorite,
            min_rating: query.min_rating,
            ..Default::default()
        };
        return song_page(&state, Some(&smart), limit, offset, sort_by, sort_order).await;
    }
    song_page(&state, None, limit, offset, sort_by, sort_order).await
}

/// 更新单曲红心喜欢或半星评分（纯 SQLite 持久化，不修改音频原文件，只读曲库亦可使用）。
///
/// # 参数
/// - `state`：应用状态
/// - `song_id`：歌曲 ID
/// - `request`：偏好更新载荷（`is_favorite` 与 `rating` 各自独立可选）
///
/// # 返回值
/// - `Result<Json<ApiResponse<SongPreferenceResponse>>, ApiError>`：更新后的偏好状态
#[utoipa::path(
    patch,
    path = "/api/library/songs/{id}/preference",
    params(
        ("id" = i64, Path, description = "歌曲 ID")
    ),
    request_body = UpdateSongPreferenceRequest,
    responses(
        (status = 200, description = "更新后的单曲喜欢与半星评分状态", body = crate::api::response::ApiResponse<SongPreferenceResponse>),
        (status = 400, description = "评分超出 0..=10 范围或未提供任何更新字段"),
        (status = 404, description = "歌曲不存在")
    )
)]
pub async fn update_song_preference(
    State(state): State<AppState>,
    Path(song_id): Path<i64>,
    Json(request): Json<UpdateSongPreferenceRequest>,
) -> Result<Json<ApiResponse<SongPreferenceResponse>>, ApiError> {
    if request.is_favorite.is_none() && request.rating.is_none() {
        return Err(ApiError::invalid_request("preference_patch_empty"));
    }
    if request.rating.is_some_and(|r| r > 10) {
        return Err(ApiError::invalid_request("invalid_song_rating"));
    }
    let updated = state
        .library
        .repository()
        .update_song_preference(song_id, request.is_favorite, request.rating)
        .await
        .map_err(|err| {
            let msg = err.to_string();
            if msg.starts_with("song_not_found:") {
                ApiError::not_found(msg)
            } else {
                ApiError::from(err)
            }
        })?;
    Ok(Json(ApiResponse::ok(SongPreferenceResponse {
        song_id: updated.song_id,
        is_favorite: updated.is_favorite,
        rating: updated.rating,
        rated_at: updated.rated_at,
    })))
}

/// 查询单曲详情。
///
/// # 参数
/// - `state`：应用状态
/// - `song_id`：歌曲 ID
///
/// # 返回值
/// - `Result<Json<ApiResponse<LibrarySongDetail>>, ApiError>`：歌曲详情
#[utoipa::path(
    get,
    path = "/api/library/songs/{id}",
    params(
        ("id" = i64, Path, description = "歌曲 ID")
    ),
    responses(
        (status = 200, description = "歌曲详情", body = crate::api::response::ApiResponse<LibrarySongDetail>)
    )
)]
pub async fn show_song(
    State(state): State<AppState>,
    Path(song_id): Path<i64>,
) -> Result<Json<ApiResponse<LibrarySongDetail>>, ApiError> {
    let repo = LibraryRepository::new(state.settings.clone());
    let record = repo
        .track_content(song_id)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::not_found(format!("song_not_found:{song_id}")))?;

    let read_only = state
        .library
        .check_writable(std::path::Path::new(&record.path))
        .await
        .is_err();
    let metadata_source_kind = if record.has_metadata_overlay {
        "overlay"
    } else {
        "embedded"
    }
    .to_string();

    let tags = crate::domain::library::tags::get_song_tags(&state.settings, song_id)
        .await
        .map_err(ApiError::from)?;
    let custom_fields =
        crate::domain::library::tags::get_song_custom_fields(&state.settings, song_id)
            .await
            .map_err(ApiError::from)?;

    Ok(Json(ApiResponse::ok(LibrarySongDetail {
        id: record.song_id,
        audio_hash: record.audio_hash,
        title: record.title,
        artist: record.artist,
        album: record.album,
        genre: record.genre,
        track_no: record.track_no,
        disc_no: record.disc_no,
        year: record.year,
        bpm: record.bpm,
        language: record.language,
        grouping: record.grouping,
        comment: record.comment,
        composer: record.composer,
        lyricist: record.lyricist,
        arranger: record.arranger,
        compilation: record.compilation,
        musicbrainz_track_id: record.musicbrainz_track_id,
        isrc: record.isrc,
        tags,
        custom_fields,
        metadata_source_kind,
        has_metadata_overlay: record.has_metadata_overlay,
        read_only,
        path: record.path,
        duration_seconds: record.duration_seconds,
        lyrics: record.lyrics,
        lyrics_source_kind: record.lyrics_source_kind,
        format: record.format,
        bitrate: record.bitrate,
        sample_rate: record.sample_rate,
        is_favorite: record.is_favorite,
        rating: record.rating,
        rated_at: record.rated_at,
    })))
}

/// 列出艺术家。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Result<Json<ApiResponse<Vec<LibraryArtistItem>>>, ApiError>`：艺术家列表
#[utoipa::path(
    get,
    path = "/api/library/artists",
    responses(
        (status = 200, description = "艺术家列表", body = crate::api::response::ApiResponse<Vec<LibraryArtistItem>>)
    )
)]
pub async fn list_artists(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<Vec<LibraryArtistItem>>>, ApiError> {
    let repo = LibraryRepository::new(state.settings.clone());
    let items = repo
        .list_artists()
        .await
        .map_err(ApiError::from)?
        .into_iter()
        .map(|model| LibraryArtistItem {
            id: model.id,
            name: model.name,
            song_count: model.song_count,
            album_count: model.album_count,
            cover_song_id: model.cover_song_id,
            latest_added_at: model.latest_added_at,
        })
        .collect();
    Ok(Json(ApiResponse::ok(items)))
}

/// 查询单个艺术家详情、名下专辑与全部曲目。
///
/// # 参数
/// - `state`：应用状态
/// - `artist_id`：艺术家 ID
///
/// # 返回值
/// - `Result<Json<ApiResponse<LibraryArtistDetailResponse>>, ApiError>`：艺术家详情
#[utoipa::path(
    get,
    path = "/api/library/artists/{id}",
    params(
        ("id" = i64, Path, description = "艺术家 ID")
    ),
    responses(
        (status = 200, description = "艺术家详情、专辑与曲目清单", body = crate::api::response::ApiResponse<LibraryArtistDetailResponse>),
        (status = 404, description = "艺术家不存在")
    )
)]
pub async fn show_artist(
    State(state): State<AppState>,
    Path(artist_id): Path<i64>,
) -> Result<Json<ApiResponse<LibraryArtistDetailResponse>>, ApiError> {
    let repo = LibraryRepository::new(state.settings.clone());
    let detail = repo
        .artist_detail(artist_id)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::not_found(format!("artist_not_found:{artist_id}")))?;
    let albums = detail
        .albums
        .into_iter()
        .map(|model| LibraryAlbumItem {
            id: model.id,
            title: model.title,
            year: model.year,
            artist: model.artist,
            song_count: model.song_count,
            cover_song_id: model.cover_song_id,
            latest_added_at: model.latest_added_at,
            preview_tracks: model.preview_tracks,
        })
        .collect();
    let songs = detail
        .songs
        .into_iter()
        .map(|song| LibrarySongSummary {
            id: song.id,
            title: song.title,
            artist: song.artist,
            album: song.album,
            duration_seconds: song.duration_seconds,
            lyrics_source_kind: song.lyrics_source_kind,
            is_favorite: song.is_favorite,
            rating: song.rating,
            added_at: song.added_at,
            file_mtime: song.file_mtime,
            relative_path: song.relative_path,
            lyrics_match: None,
        })
        .collect();
    Ok(Json(ApiResponse::ok(LibraryArtistDetailResponse {
        id: detail.artist.id,
        name: detail.artist.name,
        song_count: detail.artist.song_count,
        album_count: detail.artist.album_count,
        cover_song_id: detail.artist.cover_song_id,
        latest_added_at: detail.artist.latest_added_at,
        albums,
        songs,
    })))
}

/// 列出专辑。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Result<Json<ApiResponse<Vec<LibraryAlbumItem>>>, ApiError>`：专辑列表
#[utoipa::path(
    get,
    path = "/api/library/albums",
    responses(
        (status = 200, description = "专辑列表", body = crate::api::response::ApiResponse<Vec<LibraryAlbumItem>>)
    )
)]
pub async fn list_albums(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<Vec<LibraryAlbumItem>>>, ApiError> {
    let repo = LibraryRepository::new(state.settings.clone());
    let items = repo
        .list_albums()
        .await
        .map_err(ApiError::from)?
        .into_iter()
        .map(|model| LibraryAlbumItem {
            id: model.id,
            title: model.title,
            year: model.year,
            artist: model.artist,
            song_count: model.song_count,
            cover_song_id: model.cover_song_id,
            latest_added_at: model.latest_added_at,
            preview_tracks: model.preview_tracks,
        })
        .collect();
    Ok(Json(ApiResponse::ok(items)))
}

/// 查询单张专辑详情及其曲目列表。
///
/// # 参数
/// - `state`：应用状态
/// - `album_id`：专辑 ID
///
/// # 返回值
/// - `Result<Json<ApiResponse<LibraryAlbumDetailResponse>>, ApiError>`：专辑详情
#[utoipa::path(
    get,
    path = "/api/library/albums/{id}",
    params(
        ("id" = i64, Path, description = "专辑 ID")
    ),
    responses(
        (status = 200, description = "专辑详情与曲目清单", body = crate::api::response::ApiResponse<LibraryAlbumDetailResponse>),
        (status = 404, description = "专辑不存在")
    )
)]
pub async fn show_album(
    State(state): State<AppState>,
    Path(album_id): Path<i64>,
) -> Result<Json<ApiResponse<LibraryAlbumDetailResponse>>, ApiError> {
    let repo = LibraryRepository::new(state.settings.clone());
    let detail = repo
        .album_detail(album_id)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::not_found(format!("album_not_found:{album_id}")))?;
    let songs = detail
        .songs
        .into_iter()
        .map(|song| LibrarySongSummary {
            id: song.id,
            title: song.title,
            artist: song.artist,
            album: song.album,
            duration_seconds: song.duration_seconds,
            lyrics_source_kind: song.lyrics_source_kind,
            is_favorite: song.is_favorite,
            rating: song.rating,
            added_at: song.added_at,
            file_mtime: song.file_mtime,
            relative_path: song.relative_path,
            lyrics_match: None,
        })
        .collect();
    Ok(Json(ApiResponse::ok(LibraryAlbumDetailResponse {
        id: detail.album.id,
        title: detail.album.title,
        year: detail.album.year,
        artist: detail.album.artist,
        song_count: detail.album.song_count,
        cover_song_id: detail.album.cover_song_id,
        latest_added_at: detail.album.latest_added_at,
        songs,
    })))
}

/// SmartQuery 搜索歌曲。
///
/// # 参数
/// - `state`：应用状态
/// - `query`：搜索参数
///
/// # 返回值
/// - `Result<Json<ApiResponse<LibrarySongPage>>, ApiError>`：搜索分页结果
#[utoipa::path(
    get,
    path = "/api/library/search",
    params(LibrarySearchQuery),
    responses(
        (status = 200, description = "搜索结果", body = crate::api::response::ApiResponse<LibrarySongPage>)
    )
)]
pub async fn search(
    State(state): State<AppState>,
    Query(query): Query<LibrarySearchQuery>,
) -> Result<Json<ApiResponse<LibrarySongPage>>, ApiError> {
    if query.min_rating.is_some_and(|r| r > 10) {
        return Err(ApiError::invalid_request("invalid_min_rating"));
    }
    let (limit, offset) = normalize_page(query.limit, query.offset);
    let mut smart = SmartQuery::parse(&query.query)
        .map_err(|_| ApiError::invalid_request("invalid_search_query"))?;
    if let Some(fav) = query.favorite {
        smart.favorite = Some(fav);
    }
    if let Some(min_r) = query.min_rating {
        smart.min_rating = Some(
            smart
                .min_rating
                .map_or(min_r, |existing| existing.max(min_r)),
        );
    }
    let sort_by = query.sort_by.unwrap_or_default();
    let sort_order = query.sort_order.unwrap_or(match sort_by {
        TrackSortBy::AddedAt | TrackSortBy::FileMtime | TrackSortBy::Rating => SortOrder::Desc,
        _ => SortOrder::Asc,
    });
    song_page(&state, Some(&smart), limit, offset, sort_by, sort_order).await
}

/// 读取后端保存的全部视图排序偏好（用于跨浏览器与桌面端同步记忆）。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Result<Json<ApiResponse<ViewPreferencesResponse>>, ApiError>`：视图偏好列表
#[utoipa::path(
    get,
    path = "/api/user/view-preferences",
    responses(
        (status = 200, description = "所有视图排序偏好", body = crate::api::response::ApiResponse<ViewPreferencesResponse>)
    )
)]
pub async fn list_view_preferences(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<ViewPreferencesResponse>>, ApiError> {
    let items = state
        .library
        .repository()
        .list_view_preferences()
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(ViewPreferencesResponse { items })))
}

/// 保存或更新单个视图的排序偏好（纯 SQLite 持久化，只读曲库亦可使用）。
///
/// # 参数
/// - `state`：应用状态
/// - `view_key`：视图标识（如 `library`、`favorites`、`folders`、`playlist:VocaloidCN`）
/// - `request`：排序维度与方向
///
/// # 返回值
/// - `Result<Json<ApiResponse<ViewPreferenceRecord>>, ApiError>`：保存后的偏好记录
#[utoipa::path(
    put,
    path = "/api/user/view-preferences/{view_key}",
    params(
        ("view_key" = String, Path, description = "视图标识键")
    ),
    request_body = UpdateViewPreferenceRequest,
    responses(
        (status = 200, description = "已保存的视图排序偏好", body = crate::api::response::ApiResponse<ViewPreferenceRecord>),
        (status = 400, description = "视图标识为空或过长")
    )
)]
pub async fn upsert_view_preference(
    State(state): State<AppState>,
    Path(view_key): Path<String>,
    Json(request): Json<UpdateViewPreferenceRequest>,
) -> Result<Json<ApiResponse<ViewPreferenceRecord>>, ApiError> {
    let key = view_key.trim();
    if key.is_empty() || key.chars().count() > 128 {
        return Err(ApiError::invalid_request("invalid_view_key"));
    }
    let saved = state
        .library
        .repository()
        .upsert_view_preference(key, request.sort_by, request.sort_order)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(saved)))
}

/// 文件夹浏览查询参数。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema, IntoParams)]
pub struct LibraryFoldersQuery {
    /// 可选曲库根目录 ID（缺省默认第一个已注册根目录）。
    #[serde(default)]
    pub root_id: Option<i64>,
    /// 可选相对目录路径（POSIX `/` 分隔，空字符串表示根目录顶层）。
    #[serde(default)]
    pub dir: Option<String>,
    /// 是否递归包含子目录歌曲（默认 `true`）。
    #[serde(default)]
    pub recursive: Option<bool>,
}

/// 浏览曲库根目录下的文件夹层级与实时曲目列表（同时标注已固定为动态歌单的目录）。
///
/// # 参数
/// - `state`：应用状态
/// - `query`：根目录、相对目录与递归参数
///
/// # 返回值
/// - `Result<Json<ApiResponse<crate::domain::playlist::folder::LibraryFolderBrowseResponse>>, ApiError>`：文件夹视图快照
#[utoipa::path(
    get,
    path = "/api/library/folders",
    params(LibraryFoldersQuery),
    responses(
        (status = 200, description = "曲库文件夹层级与曲目视图", body = crate::api::response::ApiResponse<crate::domain::playlist::folder::LibraryFolderBrowseResponse>),
        (status = 400, description = "相对目录路径非法")
    )
)]
pub async fn browse_folders(
    State(state): State<AppState>,
    Query(query): Query<LibraryFoldersQuery>,
) -> Result<Json<ApiResponse<crate::domain::playlist::folder::LibraryFolderBrowseResponse>>, ApiError>
{
    let recursive = query.recursive.unwrap_or(true);
    let data = state
        .playlists
        .browse_folders(query.root_id, query.dir.as_deref(), recursive)
        .await
        .map_err(|err| {
            if err.to_string() == "invalid_folder_path" {
                ApiError::invalid_request("invalid_folder_path")
            } else {
                ApiError::from(err)
            }
        })?;
    Ok(Json(ApiResponse::ok(data)))
}

/// 返回库统计。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Result<Json<ApiResponse<LibraryStatsResponse>>, ApiError>`：统计结果
#[utoipa::path(
    get,
    path = "/api/library/stats",
    responses(
        (status = 200, description = "库统计", body = crate::api::response::ApiResponse<LibraryStatsResponse>)
    )
)]
pub async fn stats(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<LibraryStatsResponse>>, ApiError> {
    let repo = LibraryRepository::new(state.settings.clone());
    let stats = repo.library_stats().await.map_err(ApiError::from)?;

    Ok(Json(ApiResponse::ok(LibraryStatsResponse {
        songs: stats.songs,
        artists: stats.artists,
        albums: stats.albums,
        favorites: stats.favorites,
    })))
}

/// 列出最近播放（按 played_at 倒序）。
///
/// # 参数
/// - `state`：应用状态
/// - `query`：limit
///
/// # 返回值
/// - `Result<Json<ApiResponse<LibraryRecentResponse>>, ApiError>`：最近列表
#[utoipa::path(
    get,
    path = "/api/library/recent",
    params(LibraryRecentQuery),
    responses(
        (status = 200, description = "最近播放列表", body = crate::api::response::ApiResponse<LibraryRecentResponse>)
    )
)]
pub async fn list_recent(
    State(state): State<AppState>,
    Query(query): Query<LibraryRecentQuery>,
) -> Result<Json<ApiResponse<LibraryRecentResponse>>, ApiError> {
    let limit = query.limit.unwrap_or(DEFAULT_LIMIT) as usize;
    let repo =
        crate::domain::library::play_history::PlayHistoryRepository::new(state.settings.clone());
    let items = repo
        .list_recent(limit)
        .await
        .map_err(ApiError::from)?
        .into_iter()
        .map(|item| LibraryRecentItem {
            song_id: item.song_id,
            title: item.title,
            artist: item.artist,
            album: item.album,
            played_at: item.played_at,
            duration_seconds: item.duration_seconds,
            path: item.path,
            source: item.source,
        })
        .collect();
    Ok(Json(ApiResponse::ok(LibraryRecentResponse { items })))
}

/// 返回歌曲歌词。
///
/// # 参数
/// - `state`：应用状态
/// - `song_id`：歌曲 ID
///
/// # 返回值
/// - `Result<Json<ApiResponse<LibraryLyricsResponse>>, ApiError>`：歌词结果
#[utoipa::path(
    get,
    path = "/api/library/songs/{id}/lyrics",
    params(
        ("id" = i64, Path, description = "歌曲 ID")
    ),
    responses(
        (status = 404, description = "歌曲不存在"),
        (status = 304, description = "歌词内容未变化（命中 ETag）"),
        (status = 200, description = "歌曲歌词", body = crate::api::response::ApiResponse<LibraryLyricsResponse>)
    )
)]
pub async fn song_lyrics(
    State(state): State<AppState>,
    Path(song_id): Path<i64>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let view = state.library.song_lyrics(song_id).await?;
    let etag_material = format!(
        "{}|{}|{}|{}",
        view.lyrics_source_kind,
        view.lyrics_format.as_deref().unwrap_or(""),
        view.lyrics_source_path.as_deref().unwrap_or(""),
        view.raw.as_deref().unwrap_or("")
    );
    let etag = format!(
        "\"{}\"",
        crate::domain::storage::BlobStore::sha256_hex(etag_material.as_bytes())
    );
    let cache_control = "private, no-cache, must-revalidate";

    if headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|inm| {
            inm.split(',')
                .any(|candidate| candidate.trim() == etag || candidate.trim() == "*")
        })
    {
        return Ok((
            StatusCode::NOT_MODIFIED,
            [
                (
                    header::ETAG,
                    HeaderValue::from_str(&etag).unwrap_or_else(|_| HeaderValue::from_static("")),
                ),
                (
                    header::CACHE_CONTROL,
                    HeaderValue::from_static(cache_control),
                ),
            ],
        )
            .into_response());
    }

    let body = Json(ApiResponse::ok(LibraryLyricsResponse {
        song_id: view.song_id,
        raw: view.raw,
        lyrics: view.plain.clone(),
        plain: view.plain,
        timed: view
            .timed
            .into_iter()
            .map(|line| TimedLyricLineResponse {
                timestamp_seconds: line.timestamp_seconds,
                text: line.text,
            })
            .collect(),
        lyrics_source_kind: view.lyrics_source_kind,
        lyrics_format: view.lyrics_format,
        lyrics_source_path: view.lyrics_source_path,
    }));

    Ok((
        StatusCode::OK,
        [
            (
                header::ETAG,
                HeaderValue::from_str(&etag).unwrap_or_else(|_| HeaderValue::from_static("")),
            ),
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static(cache_control),
            ),
        ],
        body,
    )
        .into_response())
}

/// 按策略保存歌曲基础元数据（支持快速本地覆盖层 `overlay` 或原子写回音频本体 `embedded`，只读自动回落，绝不修改文件路径）。
///
/// # 参数
/// - `state`：应用状态
/// - `song_id`：目标歌曲 ID
/// - `req`：基础元数据补丁与可选单次策略覆盖
///
/// # 返回值
/// - `Result<Json<ApiResponse<UpdateSongTagsResponse>>, ApiError>`：落盘模式与最新元数据摘要
#[utoipa::path(
    patch,
    path = "/api/library/songs/{id}/tags",
    params(
        ("id" = i64, Path, description = "歌曲 ID")
    ),
    request_body = UpdateSongTagsRequest,
    responses(
        (status = 403, description = "曲库只读且关闭了覆盖层回落"),
        (status = 404, description = "歌曲或文件不存在"),
        (status = 409, description = "写入期间文件发生变化"),
        (status = 200, description = "保存并校验后的最新元数据摘要", body = crate::api::response::ApiResponse<UpdateSongTagsResponse>)
    )
)]
pub async fn update_song_tags(
    State(state): State<AppState>,
    Path(song_id): Path<i64>,
    Json(req): Json<UpdateSongTagsRequest>,
) -> Result<Json<ApiResponse<UpdateSongTagsResponse>>, ApiError> {
    let mut extended_set_fields = std::collections::BTreeMap::new();
    if let Some(year) = req.year {
        extended_set_fields.insert(
            "year".to_string(),
            if year > 0 {
                year.to_string()
            } else {
                String::new()
            },
        );
    }
    if let Some(bpm) = req.bpm {
        extended_set_fields.insert(
            "bpm".to_string(),
            if bpm > 0 {
                bpm.to_string()
            } else {
                String::new()
            },
        );
    }
    if let Some(ref language) = req.language {
        extended_set_fields.insert("language".to_string(), language.trim().to_string());
    }
    if let Some(ref grouping) = req.grouping {
        extended_set_fields.insert("grouping".to_string(), grouping.trim().to_string());
    }
    if let Some(ref comment) = req.comment {
        extended_set_fields.insert("comment".to_string(), comment.trim().to_string());
    }
    if let Some(ref composer) = req.composer {
        extended_set_fields.insert("composer".to_string(), composer.trim().to_string());
    }
    if let Some(ref lyricist) = req.lyricist {
        extended_set_fields.insert("lyricist".to_string(), lyricist.trim().to_string());
    }
    if let Some(ref arranger) = req.arranger {
        extended_set_fields.insert("arranger".to_string(), arranger.trim().to_string());
    }
    if let Some(compilation) = req.compilation {
        extended_set_fields.insert(
            "compilation".to_string(),
            if compilation { "1" } else { "0" }.to_string(),
        );
    }
    if let Some(ref mbid) = req.musicbrainz_track_id {
        extended_set_fields.insert("musicbrainz_track_id".to_string(), mbid.trim().to_string());
    }
    if let Some(ref isrc) = req.isrc {
        extended_set_fields.insert("isrc".to_string(), isrc.trim().to_string());
    }

    let patch = crate::domain::library::tag_writer::EmbeddedTagPatch {
        title: req.title,
        artist: req.artist,
        album: req.album,
        genre: req.genre,
        track_no: req.track_no,
        disc_no: req.disc_no,
        year: req.year,
        bpm: req.bpm,
        language: req.language,
        grouping: req.grouping,
        comment: req.comment,
        composer: req.composer,
        lyricist: req.lyricist,
        arranger: req.arranger,
        compilation: req.compilation,
        musicbrainz_track_id: req.musicbrainz_track_id,
        isrc: req.isrc,
        lyrics: req.lyrics,
        cover: None,
        ..Default::default()
    };

    let saved = state
        .library
        .update_song_tags_with_policy(
            song_id,
            &patch,
            req.strategy,
            req.allow_overlay_fallback.unwrap_or(true),
        )
        .await?;

    if !extended_set_fields.is_empty() {
        let _ = crate::domain::library::tags::modify_library_songs(
            &state.settings,
            &crate::domain::library::tags::ModifySongsRequest {
                song_ids: Some(vec![song_id]),
                set_fields: extended_set_fields,
                dry_run: false,
                embed: false,
                ..Default::default()
            },
        )
        .await?;
    }

    Ok(Json(ApiResponse::ok(UpdateSongTagsResponse {
        song_id: saved.song_id,
        title: saved.title,
        artist: saved.artist,
        album: saved.album,
        genre: saved.genre,
        track_no: saved.track_no,
        disc_no: saved.disc_no,
        has_lyrics: saved.has_lyrics,
        lyrics_source_kind: saved.lyrics_source_kind,
        storage_mode: saved.storage_mode,
        used_overlay_fallback: saved.used_overlay_fallback,
    })))
}

/// 查询当前生效的歌曲信息默认保存策略（基础元数据 / 封面 / 歌词）。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Result<Json<ApiResponse<LibraryEditPolicy>>, ApiError>`：当前生效的三类保存策略
#[utoipa::path(
    get,
    path = "/api/library/edit-policy",
    operation_id = "library_get_edit_policy",
    responses(
        (status = 200, description = "歌曲信息默认保存策略", body = crate::api::response::ApiResponse<LibraryEditPolicy>)
    ),
    security(("bearerAuth" = []))
)]
pub async fn get_edit_policy(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<LibraryEditPolicy>>, ApiError> {
    let policy = state.library.repository().get_edit_policy().await?;
    Ok(Json(ApiResponse::ok(policy)))
}

/// 持久化更新歌曲信息默认保存策略（基础元数据 / 封面 / 歌词；纯 SQLite 持久化，只读曲库可用）。
///
/// # 参数
/// - `state`：应用状态
/// - `req`：待更新的保存策略补丁
///
/// # 返回值
/// - `Result<Json<ApiResponse<LibraryEditPolicy>>, ApiError>`：更新后的完整保存策略
#[utoipa::path(
    put,
    path = "/api/library/edit-policy",
    operation_id = "library_update_edit_policy",
    request_body = UpdateLibraryEditPolicyInput,
    responses(
        (status = 200, description = "更新后的歌曲信息保存策略", body = crate::api::response::ApiResponse<LibraryEditPolicy>)
    ),
    security(("bearerAuth" = []))
)]
pub async fn update_edit_policy(
    State(state): State<AppState>,
    Json(req): Json<UpdateLibraryEditPolicyInput>,
) -> Result<Json<ApiResponse<LibraryEditPolicy>>, ApiError> {
    let policy = state.library.repository().upsert_edit_policy(&req).await?;
    Ok(Json(ApiResponse::ok(policy)))
}
