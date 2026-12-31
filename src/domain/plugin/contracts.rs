use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// 插件返回的曲目条目（供音源搜索与歌单导入复用）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct PluginTrack {
    /// 插件内部曲目唯一 ID（用于后续 `resolveStream`）。
    pub id: String,
    /// 曲目标题。
    pub title: String,
    /// 艺人名称。
    #[serde(default)]
    pub artist: String,
    /// 专辑名称。
    #[serde(default)]
    pub album: String,
    /// 时长（秒）。
    #[serde(default)]
    pub duration_seconds: Option<f64>,
    /// 封面图片 URL（须命中同一插件域名白名单才可下载）。
    #[serde(default)]
    pub cover_url: Option<String>,
    /// 可选曲目号。
    #[serde(default)]
    pub track_number: Option<u32>,
    /// 可选发行年份。
    #[serde(default)]
    pub year: Option<u32>,
    /// 可选流派。
    #[serde(default)]
    pub genre: Option<String>,
    /// 可选可用音质标签列表（如 `["flac", "320k", "128k"]`）。
    #[serde(default)]
    pub available_qualities: Vec<String>,
    /// 归属插件 ID（由宿主机聚合时回填）。
    #[serde(default)]
    pub plugin_id: Option<String>,
}

/// 扩展点 1A：音源搜索请求。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct TrackSearchRequest {
    /// 搜索关键字。
    pub query: String,
    /// 可选艺人过滤。
    #[serde(default)]
    pub artist: Option<String>,
    /// 可选专辑过滤。
    #[serde(default)]
    pub album: Option<String>,
    /// 返回条数上限（默认 20）。
    #[serde(default)]
    pub limit: Option<u32>,
}

/// 扩展点 1A：音源搜索响应。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct TrackSearchResponse {
    /// 命中的曲目列表。
    #[serde(default)]
    pub tracks: Vec<PluginTrack>,
}

/// 扩展点 1B：音源流地址解析请求。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct StreamResolveRequest {
    /// 来自 `searchTracks` / `importPlaylist` 的曲目 ID。
    pub track_id: String,
    /// 期望音质（如 `"lossless"` / `"flac"` / `"320k"` / `"highest"`）。
    #[serde(default)]
    pub preferred_quality: Option<String>,
}

/// 扩展点 1B：音源流地址解析响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct StreamResolveResponse {
    /// 可下载/流式播放的音频 URL（宿主机将强制校验域名白名单）。
    pub url: String,
    /// 音频容器/扩展名（如 `"flac"` / `"m4a"` / `"mp3"` / `"ogg"`）。
    #[serde(default = "default_audio_format")]
    pub format: String,
    /// 估算码率（kbps）。
    #[serde(default)]
    pub bitrate_kbps: Option<u32>,
    /// 采样率（Hz）。
    #[serde(default)]
    pub sample_rate: Option<u32>,
    /// 音质标识（如 `"lossless"` / `"hires"` / `"320k"`）。
    #[serde(default)]
    pub quality: Option<String>,
    /// 请求音频流所需的自定义 HTTP 请求头（如 Referer）。
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    /// 可选流链接过期 Unix 秒时间戳。
    #[serde(default)]
    pub expires_at: Option<i64>,
}

/// 默认音频扩展名。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `String`：默认 `"mp3"`
fn default_audio_format() -> String {
    "mp3".to_string()
}

/// 扩展点 2：歌词搜索请求。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct LyricsSearchRequest {
    /// 曲目标题。
    pub title: String,
    /// 可选艺人名。
    #[serde(default)]
    pub artist: Option<String>,
    /// 可选专辑名。
    #[serde(default)]
    pub album: Option<String>,
    /// 可选曲目时长（秒）。
    #[serde(default)]
    pub duration_seconds: Option<f64>,
    /// 可选平台外部曲目 ID（用于从 `scrapeMetadata` 候选两阶段精准拉取歌词）。
    #[serde(default)]
    pub external_id: Option<String>,
    /// 是否优先返回逐字歌词（如 YRC / QRC / KRC）。
    #[serde(default)]
    pub prefer_verbatim: Option<bool>,
}

/// 单条插件歌词候选。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct PluginLyricsCandidate {
    /// 候选标识。
    #[serde(default)]
    pub id: Option<String>,
    /// 匹配曲目标题。
    #[serde(default)]
    pub title: Option<String>,
    /// 匹配艺人。
    #[serde(default)]
    pub artist: Option<String>,
    /// 歌词格式标识（`lrc` / `yrc` / `qrc` / `krc` / `plain`）。
    #[serde(default)]
    pub format: Option<String>,
    /// 逐字歌词原文（如 YRC / QRC / KRC，优先供前端 60fps 逐字渲染）。
    #[serde(default)]
    pub verbatim_lyrics: Option<String>,
    /// 带时间轴的 LRC 歌词文本（优先内嵌到音频文件）。
    #[serde(default)]
    pub synced_lyrics: Option<String>,
    /// 纯文本歌词（无时间轴兜底）。
    #[serde(default)]
    pub plain_lyrics: Option<String>,
    /// 可选译文 LRC。
    #[serde(default)]
    pub translated_lyrics: Option<String>,
    /// 可选罗马音/音译 LRC。
    #[serde(default)]
    pub romanized_lyrics: Option<String>,
    /// 来源插件 ID（由宿主机回填）。
    #[serde(default)]
    pub plugin_id: Option<String>,
    /// 插件显式标注该曲目为纯音乐/无歌词（如 LRCLIB `instrumental: true`）。
    #[serde(default)]
    pub instrumental: Option<bool>,
}

/// 扩展点 2：歌词搜索响应。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct LyricsSearchResponse {
    /// 歌词候选列表。
    #[serde(default)]
    pub candidates: Vec<PluginLyricsCandidate>,
}

/// 扩展点 3：元数据/封面刮削请求。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct MetadataScrapeRequest {
    /// 曲目标题。
    pub title: String,
    /// 可选艺人名。
    #[serde(default)]
    pub artist: Option<String>,
    /// 可选专辑名。
    #[serde(default)]
    pub album: Option<String>,
    /// 可选文件名提示（不包含完整宿主机路径，防止泄漏隐私）。
    #[serde(default)]
    pub file_name_hint: Option<String>,
}

/// 单条元数据与封面刮削候选。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct PluginMetadataCandidate {
    /// 平台侧曲目唯一 ID（供两阶段精准查词与去重使用）。
    #[serde(default)]
    pub external_id: Option<String>,
    /// 标准化曲目标题。
    #[serde(default)]
    pub title: Option<String>,
    /// 标准化艺人。
    #[serde(default)]
    pub artist: Option<String>,
    /// 标准化专辑。
    #[serde(default)]
    pub album: Option<String>,
    /// 专辑艺人。
    #[serde(default)]
    pub album_artist: Option<String>,
    /// 发行年份。
    #[serde(default)]
    pub year: Option<u32>,
    /// 完整发行日期（如 `2004-08-03`）。
    #[serde(default)]
    pub release_date: Option<String>,
    /// 流派。
    #[serde(default)]
    pub genre: Option<String>,
    /// 曲目号。
    #[serde(default)]
    pub track_number: Option<u32>,
    /// 碟片号。
    #[serde(default)]
    pub disc_number: Option<u32>,
    /// 曲目时长（秒）。
    #[serde(default)]
    pub duration_seconds: Option<f64>,
    /// 作曲。
    #[serde(default)]
    pub composer: Option<String>,
    /// 作词。
    #[serde(default)]
    pub lyricist: Option<String>,
    /// 编曲。
    #[serde(default)]
    pub arranger: Option<String>,
    /// 语言（如 `zh` / `en` / `ja`）。
    #[serde(default)]
    pub language: Option<String>,
    /// 内容分组。
    #[serde(default)]
    pub grouping: Option<String>,
    /// BPM 节拍速度。
    #[serde(default)]
    pub bpm: Option<u32>,
    /// 备注说明。
    #[serde(default)]
    pub comment: Option<String>,
    /// 封面图片 URL。
    #[serde(default)]
    pub cover_url: Option<String>,
    /// 封面像素宽度（由插件声明或宿主探测回填）。
    #[serde(default)]
    pub cover_width: Option<u32>,
    /// 封面像素高度（由插件声明或宿主探测回填）。
    #[serde(default)]
    pub cover_height: Option<u32>,
    /// 附带时间轴 LRC 歌词。
    #[serde(default)]
    pub lyrics_lrc: Option<String>,
    /// 匹配置信度（`0.0..=1.0`）。
    #[serde(default)]
    pub confidence: Option<f32>,
    /// 来源插件 ID（由宿主机回填）。
    #[serde(default)]
    pub plugin_id: Option<String>,
}

/// 扩展点 3：元数据/封面刮削响应。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct MetadataScrapeResponse {
    /// 刮削候选列表。
    #[serde(default)]
    pub candidates: Vec<PluginMetadataCandidate>,
}

/// 扩展点 4：Scrobbler 事件类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ScrobbleEventKind {
    /// 正在播放状态更新。
    NowPlaying,
    /// 已听完达到阈值，正式记入听歌记录。
    Scrobble,
}

/// 扩展点 4：Scrobbler 上报请求。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ScrobbleRequest {
    /// 事件类型。
    pub event: ScrobbleEventKind,
    /// 曲目标题。
    pub title: String,
    /// 艺人名。
    pub artist: String,
    /// 可选专辑名。
    #[serde(default)]
    pub album: Option<String>,
    /// 可选曲目时长（秒）。
    #[serde(default)]
    pub duration_seconds: Option<f64>,
    /// 开始播放的 Unix 秒时间戳。
    pub played_at_unix: i64,
}

/// 扩展点 4：Scrobbler 上报响应。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct ScrobbleResponse {
    /// 插件是否已成功接收/上报。
    #[serde(default)]
    pub accepted: bool,
    /// 可选状态说明。
    #[serde(default)]
    pub message: Option<String>,
    /// 来源插件 ID（由宿主机回填）。
    #[serde(default)]
    pub plugin_id: Option<String>,
}

/// 扩展点 5：外部歌单导入请求。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PlaylistImportRequest {
    /// 歌单链接或平台歌单 ID。
    pub url_or_id: String,
}

/// 扩展点 5：外部歌单导入响应。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct PlaylistImportResponse {
    /// 歌单名称。
    pub name: String,
    /// 歌单简介。
    #[serde(default)]
    pub description: Option<String>,
    /// 歌单封面 URL。
    #[serde(default)]
    pub cover_url: Option<String>,
    /// 导入的曲目列表。
    #[serde(default)]
    pub tracks: Vec<PluginTrack>,
    /// 来源插件 ID（由宿主机回填）。
    #[serde(default)]
    pub plugin_id: Option<String>,
}

/// 扩展点 6：发现页榜单条目。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct DiscoverTopListItem {
    /// 平台榜单 ID。
    pub id: String,
    /// 榜单名称。
    pub title: String,
    /// 可选简介。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// 可选封面 URL（前端通过 `/api/plugins/{id}/image` 代理加载）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_url: Option<String>,
    /// 可选更新频次提示（如 `"每天更新"`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_frequency: Option<String>,
    /// 可选播放量文本或计数。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub play_count: Option<u64>,
}

/// 扩展点 6：发现页榜单分组（如「官方榜」「全球榜」）。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct DiscoverTopListGroup {
    /// 分组标题。
    pub title: String,
    /// 该分组下的榜单条目列表。
    #[serde(default)]
    pub items: Vec<DiscoverTopListItem>,
}

/// 扩展点 6A：排行榜分组响应。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct DiscoverTopListsResponse {
    /// 榜单分组列表。
    #[serde(default)]
    pub groups: Vec<DiscoverTopListGroup>,
    /// 来源插件 ID（由宿主机回填）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
}

/// 扩展点 6B/6E：榜单或推荐歌单详情分页请求。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct DiscoverDetailRequest {
    /// 榜单 ID 或歌单 ID。
    pub id: String,
    /// 页码（从 1 开始，可选）。
    #[serde(default)]
    pub page: Option<u32>,
    /// 每页条数（可选）。
    #[serde(default)]
    pub limit: Option<u32>,
}

/// 扩展点 6B/6E：榜单或推荐歌单详情响应。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct DiscoverDetailResponse {
    /// 榜单或歌单 ID。
    #[serde(default)]
    pub id: String,
    /// 标题。
    #[serde(default)]
    pub title: String,
    /// 可选简介。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// 可选创建者/作者名（歌单场景）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    /// 可选封面 URL。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_url: Option<String>,
    /// 可选播放量。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub play_count: Option<u64>,
    /// 本页曲目列表。
    #[serde(default)]
    pub tracks: Vec<PluginTrack>,
    /// 是否还有下一页。
    #[serde(default)]
    pub has_more: bool,
    /// 来源插件 ID（由宿主机回填）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
}

/// 扩展点 6C：推荐歌单分类标签条目。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct DiscoverTagItem {
    /// 标签标识（传回 `getRecommendSheets` 的 `tag` 参数）。
    pub id: String,
    /// 展示名称。
    pub name: String,
}

/// 扩展点 6C：推荐歌单分类标签分组。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct DiscoverTagGroup {
    /// 分组标题（如「语种」「风格」「场景」）。
    pub title: String,
    /// 分组下的标签列表。
    #[serde(default)]
    pub tags: Vec<DiscoverTagItem>,
}

/// 扩展点 6C：推荐歌单分类标签响应。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct DiscoverSheetTagsResponse {
    /// 置顶热门标签列表。
    #[serde(default)]
    pub pinned: Vec<DiscoverTagItem>,
    /// 全部分类分组。
    #[serde(default)]
    pub groups: Vec<DiscoverTagGroup>,
    /// 来源插件 ID（由宿主机回填）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
}

/// 扩展点 6D：推荐歌单分页请求。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct DiscoverSheetsRequest {
    /// 可选分类标签（留空或 `"全部"` 表示综合推荐）。
    #[serde(default)]
    pub tag: Option<String>,
    /// 页码（从 1 开始，可选）。
    #[serde(default)]
    pub page: Option<u32>,
    /// 每页条数（可选）。
    #[serde(default)]
    pub limit: Option<u32>,
}

/// 扩展点 6D：推荐歌单卡片摘要。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct DiscoverSheetSummary {
    /// 平台歌单 ID。
    pub id: String,
    /// 歌单名称。
    pub title: String,
    /// 可选简介。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// 可选作者/创建者名。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    /// 可选封面 URL。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_url: Option<String>,
    /// 可选播放量。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub play_count: Option<u64>,
    /// 可选曲目数。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track_count: Option<u64>,
}

/// 扩展点 6D：推荐歌单分页响应。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct DiscoverSheetsResponse {
    /// 歌单摘要列表。
    #[serde(default)]
    pub sheets: Vec<DiscoverSheetSummary>,
    /// 是否还有下一页。
    #[serde(default)]
    pub has_more: bool,
    /// 来源插件 ID（由宿主机回填）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
}
