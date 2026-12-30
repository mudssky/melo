//! 听歌统计领域模型、时间窗口、口径常量与播放事件分类规则。

use serde::{Deserialize, Serialize};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use utoipa::ToSchema;

/// 有效播放的最小收听秒数阈值（满足 `>= 30s` 或 `>= 50%` 曲长即计一次有效播放）。
pub const EFFECTIVE_PLAY_MIN_SECONDS: f64 = 30.0;
/// 有效播放的最小完播比例阈值。
pub const EFFECTIVE_PLAY_MIN_RATIO: f64 = 0.5;
/// 视为「完整听完」的最小完播比例阈值。
pub const COMPLETED_PLAY_MIN_RATIO: f64 = 0.85;
/// 视为「快速跳过」的最大收听秒数阈值。
pub const SKIPPED_MAX_SECONDS: f64 = 15.0;

/// 统计时间窗口。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum StatsTimeRange {
    /// 近 7 天。
    #[serde(rename = "7d")]
    Last7Days,
    /// 近 30 天。
    #[serde(rename = "30d")]
    Last30Days,
    /// 今年（自当年 1 月 1 日起）。
    Year,
    /// 全部历史。
    #[default]
    All,
}

impl StatsTimeRange {
    /// 从查询字符串解析统计时间窗口（未知值回退到 `All`）。
    ///
    /// # 参数
    /// - `raw`：查询参数文本
    ///
    /// # 返回值
    /// - `Self`：归一化后的时间窗口枚举
    pub fn from_str_lossy(raw: Option<&str>) -> Self {
        match raw.map(str::trim).unwrap_or("all") {
            "7d" | "last_7_days" => Self::Last7Days,
            "30d" | "last_30_days" => Self::Last30Days,
            "year" | "this_year" => Self::Year,
            _ => Self::All,
        }
    }

    /// 返回当前窗口的起始 UTC RFC3339 时间戳（`All` 返回 `None`）。
    pub(super) fn since_rfc3339(self, now: OffsetDateTime) -> Option<String> {
        let cutoff = match self {
            Self::Last7Days => now - Duration::days(7),
            Self::Last30Days => now - Duration::days(30),
            Self::Year => {
                let date = time::Date::from_ordinal_date(now.year(), 1).ok()?;
                OffsetDateTime::new_utc(date, time::Time::MIDNIGHT)
            }
            Self::All => return None,
        };
        cutoff.format(&Rfc3339).ok()
    }
}

/// 播放事件分类结果（由原始收听秒数、总时长与是否自然播完决定）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayEventClassification {
    /// 是否计入有效播放（`>= 30s` 或 `>= 50%` 曲长或完整听完）。
    pub effective_play: bool,
    /// 是否完整听完（自然播完或收听比例 `>= 85%`）。
    pub completed: bool,
    /// 是否前 15 秒内快速跳过且未听完。
    pub skipped: bool,
}

/// 按统一口径判定一次播放事件的有效播放、完整听完与快速跳过标记。
///
/// 底层 `play_events` 完整保留原始 `listened_seconds` 与 `track_duration_seconds`，
/// 后续若需调整阈值，仍可基于原始流水重新聚合计算而不丢失历史数据。
///
/// # 参数
/// - `listened_seconds`：本次实际收听秒数
/// - `track_duration_seconds`：歌曲总时长（秒，可选）
/// - `naturally_ended`：是否自然播放至曲尾
///
/// # 返回值
/// - `PlayEventClassification`：分类标记
pub fn classify_play_event(
    listened_seconds: f64,
    track_duration_seconds: Option<f64>,
    naturally_ended: bool,
) -> PlayEventClassification {
    let listened = if listened_seconds.is_finite() {
        listened_seconds.max(0.0)
    } else {
        0.0
    };
    let duration = track_duration_seconds.filter(|d| d.is_finite() && *d > 0.0);
    let ratio = duration.map(|d| listened / d);

    let completed = (naturally_ended && (listened >= 5.0 || ratio.is_some_and(|r| r >= 0.5)))
        || ratio.is_some_and(|r| r >= COMPLETED_PLAY_MIN_RATIO);

    let effective_play = completed
        || listened >= EFFECTIVE_PLAY_MIN_SECONDS
        || ratio.is_some_and(|r| r >= EFFECTIVE_PLAY_MIN_RATIO && listened >= 5.0);

    let skipped = !completed && !effective_play && listened < SKIPPED_MAX_SECONDS;

    PlayEventClassification {
        effective_play,
        completed,
        skipped,
    }
}

/// 上报单次播放事件的领域入参。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct RecordPlayEventInput {
    /// 可选的既有播放事件 ID：用于同一次播放会话在 30 秒达标即时落库后，播完或切歌时原地更新最终收听时长与完播状态，避免重复计次。
    #[serde(default)]
    pub event_id: Option<i64>,
    /// 可选客户端幂等事件键（UUID）：用于桌面端离线播放事件追加补报，网络重试绝不重复计次。
    #[serde(default)]
    pub client_event_id: Option<String>,
    /// 歌曲 ID。
    pub song_id: i64,
    /// 播放来源类型（`library` / `favorites` / `playlist` / `folder` / `album` / `search` / `queue`）。
    pub context_kind: Option<String>,
    /// 播放来源稳定键（如 `playlist:夏日精选` / `folder:1:Anime` / `album:42`）。
    pub context_key: Option<String>,
    /// 播放来源展示文案（如 `歌单 · 夏日精选`）。
    pub context_label: Option<String>,
    /// 客户端设备唯一 ID。
    pub device_id: Option<String>,
    /// 客户端自动识别的默认设备名（如 `Chrome · Windows`）。
    pub device_default_name: Option<String>,
    /// 客户端类型（`web` / `tauri` / `tui` / `daemon`）。
    pub client_kind: Option<String>,
    /// 客户端平台（如 `Windows` / `macOS` / `Linux`）。
    pub platform: Option<String>,
    /// 浏览器或客户端 User-Agent。
    pub user_agent: Option<String>,
    /// 出声目标（`browser` / `daemon`）。
    pub output_target: Option<String>,
    /// 流媒体音质档位（`original` / `high` / `balanced` / `saver`）。
    pub stream_quality: Option<String>,
    /// 开始播放时间（UTC RFC3339，可选；缺省按 `ended_at - listened_seconds` 反推）。
    pub started_at: Option<String>,
    /// 结束时间（UTC RFC3339，可选；缺省取当前 UTC 时间）。
    pub ended_at: Option<String>,
    /// 本次实际收听秒数。
    pub listened_seconds: f64,
    /// 歌曲总时长（秒，可选；缺省回查 `songs` 表）。
    pub track_duration_seconds: Option<f64>,
    /// 是否自然播完至曲尾。
    #[serde(default)]
    pub naturally_ended: bool,
}

/// 桌面端离线播放单条补报入参（支持 `song_id` 或稳定 `audio_hash` 解析）。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct BatchOfflinePlayEventItem {
    /// 客户端生成的唯一幂等键（UUID，必填）。
    pub client_event_id: String,
    /// 可选歌曲 ID（优先匹配）。
    #[serde(default)]
    pub song_id: Option<i64>,
    /// 可选音频内容哈希（`song_id` 缺失或曲库搬迁重扫后兜底匹配）。
    #[serde(default)]
    pub audio_hash: Option<String>,
    /// 播放来源类型。
    #[serde(default)]
    pub context_kind: Option<String>,
    /// 播放来源稳定键。
    #[serde(default)]
    pub context_key: Option<String>,
    /// 播放来源展示文案。
    #[serde(default)]
    pub context_label: Option<String>,
    /// 客户端设备唯一 ID。
    #[serde(default)]
    pub device_id: Option<String>,
    /// 默认设备名。
    #[serde(default)]
    pub device_default_name: Option<String>,
    /// 客户端类型（默认 `tauri`）。
    #[serde(default)]
    pub client_kind: Option<String>,
    /// 平台名。
    #[serde(default)]
    pub platform: Option<String>,
    /// User-Agent。
    #[serde(default)]
    pub user_agent: Option<String>,
    /// 出声目标（`daemon` / `browser`）。
    #[serde(default)]
    pub output_target: Option<String>,
    /// 缓存音质档位。
    #[serde(default)]
    pub stream_quality: Option<String>,
    /// 开始播放时间（UTC RFC3339）。
    #[serde(default)]
    pub started_at: Option<String>,
    /// 结束播放时间（UTC RFC3339）。
    #[serde(default)]
    pub ended_at: Option<String>,
    /// 本次实际收听秒数。
    pub listened_seconds: f64,
    /// 曲目总时长秒数。
    #[serde(default)]
    pub track_duration_seconds: Option<f64>,
    /// 是否自然播完。
    #[serde(default)]
    pub naturally_ended: bool,
}

/// 批量离线播放事件补报请求体。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct BatchRecordPlayEventsRequest {
    /// 待补报的离线播放流水列表（单次上限 200 条）。
    pub events: Vec<BatchOfflinePlayEventItem>,
}

/// 批量离线播放事件补报响应。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct BatchRecordPlayEventsResponse {
    /// 本次新落库的条数。
    pub accepted: usize,
    /// 已存在相同 `client_event_id` 幂等跳过的条数。
    pub duplicates: usize,
    /// 找不到对应曲目或时长过短被忽略的条数。
    pub skipped: usize,
    /// 已确认可从客户端本地队列移除的 `client_event_id` 列表（包含新落库、重复及无效条目）。
    pub acknowledged_client_event_ids: Vec<String>,
}

/// 已落库的一条播放事件记录。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct PlayEventItem {
    /// 事件自增 ID。
    pub id: i64,
    /// 歌曲 ID（曲目被清理后可能为 `None`）。
    pub song_id: Option<i64>,
    /// 曲目标题快照。
    pub song_title: String,
    /// 艺人快照。
    pub song_artist: Option<String>,
    /// 专辑快照。
    pub song_album: Option<String>,
    /// 播放来源类型。
    pub context_kind: String,
    /// 播放来源键。
    pub context_key: Option<String>,
    /// 播放来源展示文案。
    pub context_label: Option<String>,
    /// 设备 ID。
    pub device_id: Option<String>,
    /// 设备当前展示名（优先用户昵称，其次默认名/快照）。
    pub device_name: String,
    /// 出声目标（`browser` / `daemon`）。
    pub output_target: String,
    /// 流媒体音质档位。
    pub stream_quality: Option<String>,
    /// 开始播放时间（UTC RFC3339）。
    pub started_at: String,
    /// 结束播放时间（UTC RFC3339）。
    pub ended_at: String,
    /// 实际收听秒数。
    pub listened_seconds: f64,
    /// 曲目总时长（秒）。
    pub track_duration_seconds: Option<f64>,
    /// 是否完整听完。
    pub completed: bool,
    /// 是否快速跳过。
    pub skipped: bool,
    /// 是否计为有效播放。
    pub effective_play: bool,
}

/// 单曲听歌足迹与完整统计响应。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct SongStatsResponse {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 歌曲标题。
    pub title: String,
    /// 艺人名。
    pub artist: Option<String>,
    /// 专辑名。
    pub album: Option<String>,
    /// 歌曲时长（秒）。
    pub duration_seconds: Option<f64>,
    /// 加入曲库时间。
    pub added_at: Option<String>,
    /// 累计有效播放次数。
    pub total_plays: i64,
    /// 累计完整听完次数。
    pub completed_plays: i64,
    /// 今年有效播放次数。
    pub this_year_plays: i64,
    /// 今年完整听完次数。
    pub this_year_completed_plays: i64,
    /// 近 30 天有效播放次数。
    pub last_30d_plays: i64,
    /// 累计收听总秒数（含所有收听记录）。
    pub total_listened_seconds: f64,
    /// 快速跳过次数。
    pub skip_count: i64,
    /// 完播率（`0.0..=1.0`；无有效播放时为 `0.0`）。
    pub completion_rate: f64,
    /// 首次播放时间（UTC RFC3339）。
    pub first_played_at: Option<String>,
    /// 首次播放设备名。
    pub first_played_device: Option<String>,
    /// 相遇天数（今天距首次收听的天数，首次收听当天计为 `1` 天）。
    pub days_since_first_play: Option<i64>,
    /// 上次收听时间（UTC RFC3339）。
    pub last_played_at: Option<String>,
    /// 上次收听设备名。
    pub last_played_device: Option<String>,
    /// 上次收听来源（如 `歌单 · 夏日精选`）。
    pub last_played_context: Option<String>,
    /// 单曲播放记录时间轴（按时间倒序）。
    pub events: Vec<PlayEventItem>,
}

/// 歌单/专辑/全局榜单中的曲目排行项。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct RankedSongStat {
    /// 歌曲 ID。
    pub song_id: Option<i64>,
    /// 歌曲标题。
    pub title: String,
    /// 艺人名。
    pub artist: Option<String>,
    /// 专辑名。
    pub album: Option<String>,
    /// 有效播放次数。
    pub play_count: i64,
    /// 完整听完次数。
    pub completed_plays: i64,
    /// 累计收听秒数。
    pub total_listened_seconds: f64,
    /// 最近播放时间。
    pub last_played_at: Option<String>,
}

/// 歌单 / 文件夹 / 专辑维度的聚合统计响应。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct ContextStatsResponse {
    /// 来源类型（`playlist` / `folder` / `album`）。
    pub context_kind: String,
    /// 来源键。
    pub context_key: String,
    /// 当前列表内曲目总数。
    pub total_tracks: i64,
    /// 当前列表内已有至少 1 次有效播放的曲目数（用于计算探索度）。
    pub heard_tracks: i64,
    /// 直接从本歌单/专辑发起的有效播放次数。
    pub context_plays: i64,
    /// 列表内所有曲目的累计有效播放总次数。
    pub total_plays: i64,
    /// 列表内所有曲目的累计完整听完次数。
    pub completed_plays: i64,
    /// 列表内所有曲目的累计收听总秒数。
    pub total_listened_seconds: f64,
    /// 最近一次收听时间。
    pub last_played_at: Option<String>,
    /// 本列表内最常听 Top 5 曲目。
    pub top_tracks: Vec<RankedSongStat>,
}

/// 艺人排行项。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct RankedArtistStat {
    /// 艺人名。
    pub artist: String,
    /// 有效播放次数。
    pub play_count: i64,
    /// 完整听完次数。
    pub completed_plays: i64,
    /// 累计收听秒数。
    pub total_listened_seconds: f64,
}

/// 来源歌单/专辑排行项。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct RankedContextStat {
    /// 来源类型。
    pub context_kind: String,
    /// 来源键。
    pub context_key: Option<String>,
    /// 来源展示文案。
    pub context_label: String,
    /// 有效播放次数。
    pub play_count: i64,
    /// 累计收听秒数。
    pub total_listened_seconds: f64,
    /// 最近收听时间。
    pub last_played_at: Option<String>,
}

/// 设备收听分布项。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct DeviceUsageStat {
    /// 设备 ID。
    pub device_id: Option<String>,
    /// 设备展示名。
    pub device_name: String,
    /// 有效播放次数。
    pub play_count: i64,
    /// 完整听完次数。
    pub completed_plays: i64,
    /// 累计收听秒数。
    pub total_listened_seconds: f64,
    /// 最近活跃时间。
    pub last_played_at: Option<String>,
}

/// 全局听歌画像与统计总览响应。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct ListeningOverviewResponse {
    /// 当前统计时间窗。
    pub range: StatsTimeRange,
    /// 窗口内有效播放次数。
    pub total_plays: i64,
    /// 窗口内完整听完次数。
    pub completed_plays: i64,
    /// 窗口内快速跳过次数。
    pub skip_count: i64,
    /// 窗口内累计收听总秒数。
    pub total_listened_seconds: f64,
    /// 窗口内听过的独立曲目数。
    pub unique_songs: i64,
    /// 窗口内活跃听歌天数。
    pub active_days: i64,
    /// 首次听歌时间。
    pub first_played_at: Option<String>,
    /// 最近听歌时间。
    pub last_played_at: Option<String>,
    /// 最常听单曲 Top 10。
    pub top_songs: Vec<RankedSongStat>,
    /// 最常听艺人 Top 8。
    pub top_artists: Vec<RankedArtistStat>,
    /// 最常听歌单/来源 Top 8。
    pub top_contexts: Vec<RankedContextStat>,
    /// 各终端设备收听分布。
    pub devices: Vec<DeviceUsageStat>,
    /// 最近播放流水（倒序）。
    pub recent_events: Vec<PlayEventItem>,
}

/// 客户端设备管理条目。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct ClientDeviceItem {
    /// 设备唯一 ID。
    pub device_id: String,
    /// 用户自定义设备昵称（可选）。
    pub nickname: Option<String>,
    /// 自动识别的默认名称（如 `Edge · Windows`）。
    pub default_name: String,
    /// 实际对外展示名称（优先昵称）。
    pub display_name: String,
    /// 客户端类型（`web` / `tauri` / `tui` / `daemon`）。
    pub client_kind: String,
    /// 操作系统/平台。
    pub platform: Option<String>,
    /// 首次出现时间。
    pub first_seen_at: String,
    /// 最近活跃时间。
    pub last_seen_at: String,
    /// 该设备累计有效播放次数。
    pub play_count: i64,
    /// 该设备累计完整听完次数。
    pub completed_plays: i64,
    /// 该设备累计收听秒数。
    pub total_listened_seconds: f64,
}

/// 注册或更新设备昵称入参。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct UpsertDeviceInput {
    /// 设备唯一 ID。
    pub device_id: String,
    /// 自定义昵称（空字符串视为清空昵称、恢复默认名）。
    pub nickname: Option<String>,
    /// 默认识别名（首次注册时写入，后续可选刷新）。
    pub default_name: Option<String>,
    /// 客户端类型。
    pub client_kind: Option<String>,
    /// 平台标识。
    pub platform: Option<String>,
    /// User-Agent。
    pub user_agent: Option<String>,
}
