use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use sqlx::{Row, SqlitePool};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use utoipa::ToSchema;

use crate::core::config::settings::Settings;
use crate::core::db::connection::connect;
use crate::core::error::{MeloError, MeloResult};
use crate::domain::library::play_history::PlayHistoryRepository;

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
    fn since_rfc3339(self, now: OffsetDateTime) -> Option<String> {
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

/// 听歌统计与多设备仓储服务（基于 `sqlx` SQLite）。
#[derive(Clone)]
pub struct ListeningStatsService {
    settings: Settings,
}

impl ListeningStatsService {
    /// 创建听歌统计服务。
    ///
    /// # 参数
    /// - `settings`：全局配置
    ///
    /// # 返回值
    /// - `Self`：服务实例
    pub fn new(settings: Settings) -> Self {
        Self { settings }
    }

    async fn pool(&self) -> MeloResult<SqlitePool> {
        connect(&self.settings).await
    }

    /// 记录一次播放事件流水，同步维护设备活跃状态与兼容 `play_history`。
    ///
    /// # 参数
    /// - `input`：播放事件入参
    ///
    /// # 返回值
    /// - `MeloResult<PlayEventItem>`：落库后的完整事件记录
    pub async fn record_play_event(
        &self,
        input: RecordPlayEventInput,
    ) -> MeloResult<PlayEventItem> {
        if input.song_id <= 0 {
            return Err(MeloError::Message("invalid_song_id".to_string()));
        }
        let listened_seconds = if input.listened_seconds.is_finite() {
            input.listened_seconds.clamp(0.0, 86_400.0)
        } else {
            0.0
        };
        if listened_seconds < 1.0 && !input.naturally_ended {
            return Err(MeloError::Message("listened_seconds_too_short".to_string()));
        }

        let pool = self.pool().await?;
        let client_event_id = sanitize_opt_text(input.client_event_id.as_deref(), 96);
        if let Some(ref cid) = client_event_id
            && let Some(existing) = self.find_play_event_by_client_id(&pool, cid).await?
        {
            return Ok(existing);
        }

        let song_row = sqlx::query(
            "SELECT s.id, s.title, s.audio_hash, s.duration_seconds,
                    a.name AS artist, al.title AS album
             FROM songs s
             LEFT JOIN artists a ON a.id = s.artist_id
             LEFT JOIN albums al ON al.id = s.album_id
             WHERE s.id = ?",
        )
        .bind(input.song_id)
        .fetch_optional(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        let Some(song_row) = song_row else {
            return Err(MeloError::Message("song_not_found".to_string()));
        };

        let song_title: String = song_row
            .try_get("title")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let audio_hash: Option<String> = song_row
            .try_get("audio_hash")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let song_artist: Option<String> = song_row
            .try_get("artist")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let song_album: Option<String> = song_row
            .try_get("album")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let db_duration: Option<f64> = song_row
            .try_get("duration_seconds")
            .map_err(|err| MeloError::Message(err.to_string()))?;

        let track_duration = input
            .track_duration_seconds
            .filter(|d| d.is_finite() && *d > 0.0)
            .or(db_duration);
        let classification =
            classify_play_event(listened_seconds, track_duration, input.naturally_ended);

        let now = OffsetDateTime::now_utc();
        let ended_dt = input
            .ended_at
            .as_deref()
            .and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok())
            .unwrap_or(now);
        let started_dt = input
            .started_at
            .as_deref()
            .and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok())
            .unwrap_or_else(|| {
                let dur = Duration::milliseconds((listened_seconds * 1000.0).round() as i64);
                ended_dt - dur
            });
        let started_at = started_dt
            .format(&Rfc3339)
            .unwrap_or_else(|_| now_rfc3339());
        let ended_at = ended_dt.format(&Rfc3339).unwrap_or_else(|_| now_rfc3339());

        let device_id = sanitize_opt_text(input.device_id.as_deref(), 96);
        let default_name = sanitize_opt_text(input.device_default_name.as_deref(), 120)
            .unwrap_or_else(|| "未命名设备".to_string());
        let client_kind = sanitize_opt_text(input.client_kind.as_deref(), 32)
            .unwrap_or_else(|| "web".to_string());
        let platform = sanitize_opt_text(input.platform.as_deref(), 64);
        let user_agent = sanitize_opt_text(input.user_agent.as_deref(), 320);

        let mut device_display = default_name.clone();
        if let Some(ref did) = device_id {
            let device = self
                .upsert_device_with_pool(
                    &pool,
                    UpsertDeviceInput {
                        device_id: did.clone(),
                        nickname: None,
                        default_name: Some(default_name.clone()),
                        client_kind: Some(client_kind),
                        platform,
                        user_agent,
                    },
                    &ended_at,
                )
                .await?;
            device_display = device.display_name;
        }

        let context_kind = sanitize_opt_text(input.context_kind.as_deref(), 32)
            .unwrap_or_else(|| "library".to_string());
        let context_key = sanitize_opt_text(input.context_key.as_deref(), 240);
        let context_label = sanitize_opt_text(input.context_label.as_deref(), 160);
        let output_target = sanitize_opt_text(input.output_target.as_deref(), 24)
            .unwrap_or_else(|| "browser".to_string());
        let stream_quality = sanitize_opt_text(input.stream_quality.as_deref(), 24);

        let mut updated_existing_id: Option<i64> = None;
        let mut final_started_at = started_at;
        let mut final_listened_seconds = listened_seconds;
        let mut final_track_duration = track_duration;
        let mut final_classification = classification;
        let mut should_touch_play_history = classification.effective_play;

        if let Some(existing_id) = input.event_id.filter(|id| *id > 0)
            && let Some(existing_row) = sqlx::query(
                "SELECT started_at, listened_seconds, track_duration_seconds, completed, effective_play
                 FROM play_events
                 WHERE id = ? AND song_id = ?",
            )
            .bind(existing_id)
            .bind(input.song_id)
            .fetch_optional(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?
        {
            let prev_started_at: String = existing_row
                .try_get("started_at")
                .map_err(|err| MeloError::Message(err.to_string()))?;
            let prev_listened: f64 = existing_row
                .try_get("listened_seconds")
                .map_err(|err| MeloError::Message(err.to_string()))?;
            let prev_duration: Option<f64> = existing_row
                .try_get("track_duration_seconds")
                .map_err(|err| MeloError::Message(err.to_string()))?;
            let prev_completed = existing_row
                .try_get::<i64, _>("completed")
                .map_err(|err| MeloError::Message(err.to_string()))?
                != 0;
            let prev_effective = existing_row
                .try_get::<i64, _>("effective_play")
                .map_err(|err| MeloError::Message(err.to_string()))?
                != 0;

            final_started_at = prev_started_at;
            final_listened_seconds = prev_listened.max(listened_seconds);
            final_track_duration = track_duration.or(prev_duration);

            let mut merged = classify_play_event(
                final_listened_seconds,
                final_track_duration,
                input.naturally_ended || prev_completed,
            );
            merged.completed = merged.completed || prev_completed;
            merged.effective_play = merged.effective_play || prev_effective || merged.completed;
            if merged.effective_play || merged.completed {
                merged.skipped = false;
            }
            final_classification = merged;
            // 仅在本次心跳首次跨过有效播放门槛时刷新一次 play_history
            should_touch_play_history = !prev_effective && merged.effective_play;

            sqlx::query(
                "UPDATE play_events
                 SET ended_at = ?,
                     listened_seconds = ?,
                     track_duration_seconds = ?,
                     completed = ?,
                     skipped = ?,
                     effective_play = ?,
                     output_target = ?,
                     stream_quality = ?
                 WHERE id = ? AND song_id = ?",
            )
            .bind(&ended_at)
            .bind(final_listened_seconds)
            .bind(final_track_duration)
            .bind(i64::from(final_classification.completed))
            .bind(i64::from(final_classification.skipped))
            .bind(i64::from(final_classification.effective_play))
            .bind(&output_target)
            .bind(&stream_quality)
            .bind(existing_id)
            .bind(input.song_id)
            .execute(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

            updated_existing_id = Some(existing_id);
        }

        let event_id = if let Some(existing_id) = updated_existing_id {
            existing_id
        } else {
            let result = sqlx::query(
                "INSERT INTO play_events (
                    song_id, audio_hash, song_title, song_artist, song_album,
                    context_kind, context_key, context_label,
                    device_id, device_name_snapshot, output_target, stream_quality,
                    started_at, ended_at, listened_seconds, track_duration_seconds,
                    completed, skipped, effective_play, client_event_id
                 )
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(input.song_id)
            .bind(&audio_hash)
            .bind(&song_title)
            .bind(&song_artist)
            .bind(&song_album)
            .bind(&context_kind)
            .bind(&context_key)
            .bind(&context_label)
            .bind(&device_id)
            .bind(&device_display)
            .bind(&output_target)
            .bind(&stream_quality)
            .bind(&final_started_at)
            .bind(&ended_at)
            .bind(final_listened_seconds)
            .bind(final_track_duration)
            .bind(i64::from(final_classification.completed))
            .bind(i64::from(final_classification.skipped))
            .bind(i64::from(final_classification.effective_play))
            .bind(&client_event_id)
            .execute(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
            result.last_insert_rowid()
        };

        // 有效播放同步刷新兼容的 play_history，让 Web 播放也出现在最近播放接口中（每次会话仅记一次）
        if should_touch_play_history {
            let _ = PlayHistoryRepository::new(self.settings.clone())
                .touch_play(input.song_id, Some(&context_kind))
                .await;
        }

        Ok(PlayEventItem {
            id: event_id,
            song_id: Some(input.song_id),
            song_title,
            song_artist,
            song_album,
            context_kind,
            context_key,
            context_label,
            device_id,
            device_name: device_display,
            output_target,
            stream_quality,
            started_at: final_started_at,
            ended_at,
            listened_seconds: final_listened_seconds,
            track_duration_seconds: final_track_duration,
            completed: final_classification.completed,
            skipped: final_classification.skipped,
            effective_play: final_classification.effective_play,
        })
    }

    /// 按客户端幂等键查询既有播放事件。
    async fn find_play_event_by_client_id(
        &self,
        pool: &SqlitePool,
        client_event_id: &str,
    ) -> MeloResult<Option<PlayEventItem>> {
        let row = sqlx::query(
            "SELECT e.id, e.song_id, e.song_title, e.song_artist, e.song_album,
                    e.context_kind, e.context_key, e.context_label,
                    e.device_id,
                    COALESCE(NULLIF(TRIM(d.nickname), ''), d.default_name, e.device_name_snapshot) AS device_name,
                    e.output_target, e.stream_quality,
                    e.started_at, e.ended_at, e.listened_seconds, e.track_duration_seconds,
                    e.completed, e.skipped, e.effective_play
             FROM play_events e
             LEFT JOIN client_devices d ON d.device_id = e.device_id
             WHERE e.client_event_id = ?
             LIMIT 1",
        )
        .bind(client_event_id)
        .fetch_optional(pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
        row.as_ref().map(row_to_play_event).transpose()
    }

    /// 批量幂等补报桌面端离线播放事件流水（支持 `song_id` 或稳定 `audio_hash` 归属）。
    ///
    /// # 参数
    /// - `request`：批量补报请求（单次最多处理 200 条）
    ///
    /// # 返回值
    /// - `MeloResult<BatchRecordPlayEventsResponse>`：新落库/重复/忽略计数及已确认客户端事件 ID 列表
    pub async fn record_play_events_batch(
        &self,
        request: BatchRecordPlayEventsRequest,
    ) -> MeloResult<BatchRecordPlayEventsResponse> {
        let pool = self.pool().await?;
        let mut accepted = 0usize;
        let mut duplicates = 0usize;
        let mut skipped = 0usize;
        let mut acknowledged = Vec::new();

        for item in request.events.into_iter().take(200) {
            let Some(cid) = sanitize_opt_text(Some(item.client_event_id.as_str()), 96) else {
                skipped += 1;
                continue;
            };
            if self
                .find_play_event_by_client_id(&pool, &cid)
                .await?
                .is_some()
            {
                duplicates += 1;
                acknowledged.push(cid);
                continue;
            }

            let resolved_song_id = if let Some(id) = item.song_id.filter(|v| *v > 0) {
                let exists: Option<i64> = sqlx::query_scalar("SELECT id FROM songs WHERE id = ?")
                    .bind(id)
                    .fetch_optional(&pool)
                    .await
                    .map_err(|err| MeloError::Message(err.to_string()))?;
                exists
            } else {
                None
            };

            let song_id = match resolved_song_id {
                Some(id) => Some(id),
                None => match sanitize_opt_text(item.audio_hash.as_deref(), 128) {
                    Some(hash) => {
                        sqlx::query_scalar("SELECT id FROM songs WHERE audio_hash = ? LIMIT 1")
                            .bind(hash)
                            .fetch_optional(&pool)
                            .await
                            .map_err(|err| MeloError::Message(err.to_string()))?
                    }
                    None => None,
                },
            };

            let Some(song_id) = song_id else {
                skipped += 1;
                acknowledged.push(cid);
                continue;
            };

            let single = RecordPlayEventInput {
                event_id: None,
                client_event_id: Some(cid.clone()),
                song_id,
                context_kind: item.context_kind,
                context_key: item.context_key,
                context_label: item.context_label,
                device_id: item.device_id,
                device_default_name: item.device_default_name,
                client_kind: item.client_kind.or_else(|| Some("tauri".to_string())),
                platform: item.platform,
                user_agent: item.user_agent,
                output_target: item.output_target.or_else(|| Some("daemon".to_string())),
                stream_quality: item.stream_quality,
                started_at: item.started_at,
                ended_at: item.ended_at,
                listened_seconds: item.listened_seconds,
                track_duration_seconds: item.track_duration_seconds,
                naturally_ended: item.naturally_ended,
            };

            match self.record_play_event(single).await {
                Ok(_) => {
                    accepted += 1;
                    acknowledged.push(cid);
                }
                Err(_) => {
                    skipped += 1;
                    acknowledged.push(cid);
                }
            }
        }

        Ok(BatchRecordPlayEventsResponse {
            accepted,
            duplicates,
            skipped,
            acknowledged_client_event_ids: acknowledged,
        })
    }

    /// 获取单曲听歌足迹与播放记录时间轴（自动按 `song_id` 或稳定 `audio_hash` 归集历史）。
    ///
    /// # 参数
    /// - `song_id`：歌曲 ID
    /// - `recent_limit`：返回明细条数上限（默认 50，最大 200）
    ///
    /// # 返回值
    /// - `MeloResult<SongStatsResponse>`：单曲完整统计与播放记录明细
    pub async fn get_song_stats(
        &self,
        song_id: i64,
        recent_limit: usize,
    ) -> MeloResult<SongStatsResponse> {
        let pool = self.pool().await?;
        let song_row = sqlx::query(
            "SELECT s.id, s.title, s.audio_hash, s.duration_seconds, s.added_at,
                    a.name AS artist, al.title AS album
             FROM songs s
             LEFT JOIN artists a ON a.id = s.artist_id
             LEFT JOIN albums al ON al.id = s.album_id
             WHERE s.id = ?",
        )
        .bind(song_id)
        .fetch_optional(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        let Some(song_row) = song_row else {
            return Err(MeloError::Message("song_not_found".to_string()));
        };

        let title: String = song_row
            .try_get("title")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let audio_hash: Option<String> = song_row
            .try_get("audio_hash")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let artist: Option<String> = song_row
            .try_get("artist")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let album: Option<String> = song_row
            .try_get("album")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let duration_seconds: Option<f64> = song_row
            .try_get("duration_seconds")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let added_at: Option<String> = song_row
            .try_get("added_at")
            .map_err(|err| MeloError::Message(err.to_string()))?;

        let now = OffsetDateTime::now_utc();
        let year_start = StatsTimeRange::Year
            .since_rfc3339(now)
            .unwrap_or_else(|| "1970-01-01T00:00:00Z".to_string());
        let last_30d_start = StatsTimeRange::Last30Days
            .since_rfc3339(now)
            .unwrap_or_else(|| "1970-01-01T00:00:00Z".to_string());

        let agg = sqlx::query(
            "SELECT
                COALESCE(SUM(CASE WHEN e.effective_play = 1 THEN 1 ELSE 0 END), 0) AS total_plays,
                COALESCE(SUM(CASE WHEN e.completed = 1 THEN 1 ELSE 0 END), 0) AS completed_plays,
                COALESCE(SUM(CASE WHEN e.effective_play = 1 AND e.started_at >= ? THEN 1 ELSE 0 END), 0) AS this_year_plays,
                COALESCE(SUM(CASE WHEN e.completed = 1 AND e.started_at >= ? THEN 1 ELSE 0 END), 0) AS this_year_completed_plays,
                COALESCE(SUM(CASE WHEN e.effective_play = 1 AND e.started_at >= ? THEN 1 ELSE 0 END), 0) AS last_30d_plays,
                COALESCE(SUM(e.listened_seconds), 0.0) AS total_listened_seconds,
                COALESCE(SUM(CASE WHEN e.skipped = 1 THEN 1 ELSE 0 END), 0) AS skip_count
             FROM play_events e
             WHERE e.song_id = ?
                OR (? IS NOT NULL AND e.audio_hash = ?)",
        )
        .bind(&year_start)
        .bind(&year_start)
        .bind(&last_30d_start)
        .bind(song_id)
        .bind(&audio_hash)
        .bind(&audio_hash)
        .fetch_one(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        let total_plays: i64 = agg
            .try_get("total_plays")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let completed_plays: i64 = agg
            .try_get("completed_plays")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let this_year_plays: i64 = agg
            .try_get("this_year_plays")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let this_year_completed_plays: i64 = agg
            .try_get("this_year_completed_plays")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let last_30d_plays: i64 = agg
            .try_get("last_30d_plays")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let total_listened_seconds: f64 = agg
            .try_get("total_listened_seconds")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let skip_count: i64 = agg
            .try_get("skip_count")
            .map_err(|err| MeloError::Message(err.to_string()))?;

        let first_row = sqlx::query(
            "SELECT e.started_at,
                    COALESCE(NULLIF(d.nickname, ''), d.default_name, e.device_name_snapshot, '未知设备') AS device_name
             FROM play_events e
             LEFT JOIN client_devices d ON d.device_id = e.device_id
             WHERE (e.song_id = ? OR (? IS NOT NULL AND e.audio_hash = ?))
               AND e.effective_play = 1
             ORDER BY e.started_at ASC, e.id ASC
             LIMIT 1",
        )
        .bind(song_id)
        .bind(&audio_hash)
        .bind(&audio_hash)
        .fetch_optional(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        let last_row = sqlx::query(
            "SELECT e.started_at,
                    e.context_label,
                    e.context_kind,
                    COALESCE(NULLIF(d.nickname, ''), d.default_name, e.device_name_snapshot, '未知设备') AS device_name
             FROM play_events e
             LEFT JOIN client_devices d ON d.device_id = e.device_id
             WHERE (e.song_id = ? OR (? IS NOT NULL AND e.audio_hash = ?))
               AND e.effective_play = 1
             ORDER BY e.started_at DESC, e.id DESC
             LIMIT 1",
        )
        .bind(song_id)
        .bind(&audio_hash)
        .bind(&audio_hash)
        .fetch_optional(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        let first_played_at: Option<String> = first_row
            .as_ref()
            .and_then(|row| row.try_get("started_at").ok());
        let first_played_device: Option<String> = first_row
            .as_ref()
            .and_then(|row| row.try_get("device_name").ok());
        let days_since_first_play = first_played_at
            .as_deref()
            .and_then(|ts| OffsetDateTime::parse(ts, &Rfc3339).ok())
            .map(|first_dt| ((now - first_dt).whole_days()).max(0) + 1);

        let last_played_at: Option<String> = last_row
            .as_ref()
            .and_then(|row| row.try_get("started_at").ok());
        let last_played_device: Option<String> = last_row
            .as_ref()
            .and_then(|row| row.try_get("device_name").ok());
        let last_played_context: Option<String> = last_row.as_ref().and_then(|row| {
            row.try_get::<Option<String>, _>("context_label")
                .ok()
                .flatten()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| row.try_get::<String, _>("context_kind").ok())
        });

        let limit = recent_limit.clamp(1, 200) as i64;
        let event_rows = sqlx::query(
            "SELECT e.id, e.song_id, e.song_title, e.song_artist, e.song_album,
                    e.context_kind, e.context_key, e.context_label,
                    e.device_id,
                    COALESCE(NULLIF(d.nickname, ''), d.default_name, e.device_name_snapshot, '未知设备') AS device_name,
                    e.output_target, e.stream_quality,
                    e.started_at, e.ended_at, e.listened_seconds, e.track_duration_seconds,
                    e.completed, e.skipped, e.effective_play
             FROM play_events e
             LEFT JOIN client_devices d ON d.device_id = e.device_id
             WHERE e.song_id = ?
                OR (? IS NOT NULL AND e.audio_hash = ?)
             ORDER BY e.started_at DESC, e.id DESC
             LIMIT ?",
        )
        .bind(song_id)
        .bind(&audio_hash)
        .bind(&audio_hash)
        .bind(limit)
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        let events = event_rows
            .iter()
            .map(row_to_play_event)
            .collect::<MeloResult<Vec<_>>>()?;

        let completion_rate = if total_plays > 0 {
            (completed_plays as f64 / total_plays as f64).clamp(0.0, 1.0)
        } else {
            0.0
        };

        Ok(SongStatsResponse {
            song_id,
            title,
            artist,
            album,
            duration_seconds,
            added_at,
            total_plays,
            completed_plays,
            this_year_plays,
            this_year_completed_plays,
            last_30d_plays,
            total_listened_seconds,
            skip_count,
            completion_rate,
            first_played_at,
            first_played_device,
            days_since_first_play,
            last_played_at,
            last_played_device,
            last_played_context,
            events,
        })
    }

    /// 聚合指定歌单、文件夹或专辑的收听统计与探索度。
    ///
    /// # 参数
    /// - `context_kind`：来源类型（`playlist` / `folder` / `album`）
    /// - `context_key`：来源键
    /// - `song_ids`：该歌单/专辑当前包含的曲目 ID 集合
    ///
    /// # 返回值
    /// - `MeloResult<ContextStatsResponse>`：歌单/专辑聚合统计与 Top 5 曲目
    pub async fn get_context_stats(
        &self,
        context_kind: &str,
        context_key: &str,
        song_ids: &[i64],
    ) -> MeloResult<ContextStatsResponse> {
        let pool = self.pool().await?;
        let unique_ids: Vec<i64> = {
            let mut seen = HashSet::new();
            song_ids
                .iter()
                .copied()
                .filter(|id| *id > 0 && seen.insert(*id))
                .collect()
        };
        let total_tracks = unique_ids.len() as i64;

        let context_plays: i64 = sqlx::query_scalar(
            "SELECT COUNT(*)
             FROM play_events
             WHERE context_kind = ? AND context_key = ? AND effective_play = 1",
        )
        .bind(context_kind)
        .bind(context_key)
        .fetch_one(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        if unique_ids.is_empty() {
            return Ok(ContextStatsResponse {
                context_kind: context_kind.to_string(),
                context_key: context_key.to_string(),
                total_tracks: 0,
                heard_tracks: 0,
                context_plays,
                total_plays: 0,
                completed_plays: 0,
                total_listened_seconds: 0.0,
                last_played_at: None,
                top_tracks: Vec::new(),
            });
        }

        // 用 JSON 数组 + json_each 避免 SQLite 变量上限，同时保持完全参数化防注入
        let ids_json = serde_json::to_string(&unique_ids)
            .map_err(|err| MeloError::Message(err.to_string()))?;

        let agg = sqlx::query(
            "WITH target_songs AS (
                SELECT s.id AS song_id, s.audio_hash AS audio_hash
                FROM songs s
                WHERE s.id IN (SELECT value FROM json_each(?))
             ),
             matched_events AS (
                SELECT DISTINCT e.id, e.song_id, e.audio_hash, e.effective_play, e.completed,
                       e.listened_seconds, e.started_at, ts.song_id AS matched_song_id
                FROM play_events e
                JOIN target_songs ts
                  ON e.song_id = ts.song_id
                  OR (ts.audio_hash IS NOT NULL AND e.audio_hash = ts.audio_hash)
             )
             SELECT
                COUNT(DISTINCT CASE WHEN effective_play = 1 THEN matched_song_id END) AS heard_tracks,
                COALESCE(SUM(CASE WHEN effective_play = 1 THEN 1 ELSE 0 END), 0) AS total_plays,
                COALESCE(SUM(CASE WHEN completed = 1 THEN 1 ELSE 0 END), 0) AS completed_plays,
                COALESCE(SUM(listened_seconds), 0.0) AS total_listened_seconds,
                MAX(CASE WHEN effective_play = 1 THEN started_at END) AS last_played_at
             FROM matched_events",
        )
        .bind(&ids_json)
        .fetch_one(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        let heard_tracks: i64 = agg
            .try_get("heard_tracks")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let total_plays: i64 = agg
            .try_get("total_plays")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let completed_plays: i64 = agg
            .try_get("completed_plays")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let total_listened_seconds: f64 = agg
            .try_get("total_listened_seconds")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let last_played_at: Option<String> = agg
            .try_get("last_played_at")
            .map_err(|err| MeloError::Message(err.to_string()))?;

        let top_rows = sqlx::query(
            "WITH target_songs AS (
                SELECT s.id AS song_id, s.title AS title, s.audio_hash AS audio_hash,
                       a.name AS artist, al.title AS album
                FROM songs s
                LEFT JOIN artists a ON a.id = s.artist_id
                LEFT JOIN albums al ON al.id = s.album_id
                WHERE s.id IN (SELECT value FROM json_each(?))
             ),
             matched_events AS (
                SELECT DISTINCT e.id, e.effective_play, e.completed,
                       e.listened_seconds, e.started_at,
                       ts.song_id, ts.title, ts.artist, ts.album
                FROM play_events e
                JOIN target_songs ts
                  ON e.song_id = ts.song_id
                  OR (ts.audio_hash IS NOT NULL AND e.audio_hash = ts.audio_hash)
             )
             SELECT
                song_id,
                title,
                artist,
                album,
                COALESCE(SUM(CASE WHEN effective_play = 1 THEN 1 ELSE 0 END), 0) AS play_count,
                COALESCE(SUM(CASE WHEN completed = 1 THEN 1 ELSE 0 END), 0) AS completed_plays,
                COALESCE(SUM(listened_seconds), 0.0) AS total_listened_seconds,
                MAX(started_at) AS last_played_at
             FROM matched_events
             GROUP BY song_id
             HAVING play_count > 0
             ORDER BY play_count DESC, total_listened_seconds DESC, song_id ASC
             LIMIT 5",
        )
        .bind(&ids_json)
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        let top_tracks = top_rows
            .iter()
            .map(row_to_ranked_song)
            .collect::<MeloResult<Vec<_>>>()?;

        Ok(ContextStatsResponse {
            context_kind: context_kind.to_string(),
            context_key: context_key.to_string(),
            total_tracks,
            heard_tracks,
            context_plays,
            total_plays,
            completed_plays,
            total_listened_seconds,
            last_played_at,
            top_tracks,
        })
    }

    /// 获取全局听歌画像、排行榜、设备分布与最近播放时间轴。
    ///
    /// # 参数
    /// - `range`：统计时间窗口
    /// - `recent_limit`：最近播放条数上限（默认 30，最大 100）
    ///
    /// # 返回值
    /// - `MeloResult<ListeningOverviewResponse>`：全局统计总览
    pub async fn get_overview_stats(
        &self,
        range: StatsTimeRange,
        recent_limit: usize,
    ) -> MeloResult<ListeningOverviewResponse> {
        let pool = self.pool().await?;
        let now = OffsetDateTime::now_utc();
        let since = range.since_rfc3339(now);

        let agg = sqlx::query(
            "SELECT
                COALESCE(SUM(CASE WHEN effective_play = 1 THEN 1 ELSE 0 END), 0) AS total_plays,
                COALESCE(SUM(CASE WHEN completed = 1 THEN 1 ELSE 0 END), 0) AS completed_plays,
                COALESCE(SUM(CASE WHEN skipped = 1 THEN 1 ELSE 0 END), 0) AS skip_count,
                COALESCE(SUM(listened_seconds), 0.0) AS total_listened_seconds,
                COUNT(DISTINCT CASE WHEN effective_play = 1 THEN COALESCE(audio_hash, CAST(song_id AS TEXT), song_title) END) AS unique_songs,
                COUNT(DISTINCT CASE WHEN effective_play = 1 THEN substr(started_at, 1, 10) END) AS active_days,
                MIN(CASE WHEN effective_play = 1 THEN started_at END) AS first_played_at,
                MAX(CASE WHEN effective_play = 1 THEN started_at END) AS last_played_at
             FROM play_events
             WHERE (? IS NULL OR started_at >= ?)",
        )
        .bind(&since)
        .bind(&since)
        .fetch_one(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        let top_song_rows = sqlx::query(
            "SELECT
                MAX(song_id) AS song_id,
                MAX(song_title) AS title,
                MAX(song_artist) AS artist,
                MAX(song_album) AS album,
                COALESCE(SUM(CASE WHEN effective_play = 1 THEN 1 ELSE 0 END), 0) AS play_count,
                COALESCE(SUM(CASE WHEN completed = 1 THEN 1 ELSE 0 END), 0) AS completed_plays,
                COALESCE(SUM(listened_seconds), 0.0) AS total_listened_seconds,
                MAX(started_at) AS last_played_at
             FROM play_events
             WHERE (? IS NULL OR started_at >= ?)
             GROUP BY COALESCE(audio_hash, CAST(song_id AS TEXT), song_title)
             HAVING play_count > 0
             ORDER BY play_count DESC, total_listened_seconds DESC
             LIMIT 10",
        )
        .bind(&since)
        .bind(&since)
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        let top_artist_rows = sqlx::query(
            "SELECT
                COALESCE(NULLIF(TRIM(song_artist), ''), '未知艺人') AS artist,
                COALESCE(SUM(CASE WHEN effective_play = 1 THEN 1 ELSE 0 END), 0) AS play_count,
                COALESCE(SUM(CASE WHEN completed = 1 THEN 1 ELSE 0 END), 0) AS completed_plays,
                COALESCE(SUM(listened_seconds), 0.0) AS total_listened_seconds
             FROM play_events
             WHERE (? IS NULL OR started_at >= ?)
             GROUP BY COALESCE(NULLIF(TRIM(song_artist), ''), '未知艺人')
             HAVING play_count > 0
             ORDER BY play_count DESC, total_listened_seconds DESC
             LIMIT 8",
        )
        .bind(&since)
        .bind(&since)
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        let top_context_rows = sqlx::query(
            "SELECT
                context_kind,
                context_key,
                COALESCE(NULLIF(TRIM(context_label), ''), context_kind) AS context_label,
                COALESCE(SUM(CASE WHEN effective_play = 1 THEN 1 ELSE 0 END), 0) AS play_count,
                COALESCE(SUM(listened_seconds), 0.0) AS total_listened_seconds,
                MAX(started_at) AS last_played_at
             FROM play_events
             WHERE (? IS NULL OR started_at >= ?)
             GROUP BY context_kind, COALESCE(context_key, context_label, context_kind)
             HAVING play_count > 0
             ORDER BY play_count DESC, total_listened_seconds DESC
             LIMIT 8",
        )
        .bind(&since)
        .bind(&since)
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        let device_rows = sqlx::query(
            "SELECT
                e.device_id,
                COALESCE(NULLIF(d.nickname, ''), d.default_name, e.device_name_snapshot, '未知设备') AS device_name,
                COALESCE(SUM(CASE WHEN e.effective_play = 1 THEN 1 ELSE 0 END), 0) AS play_count,
                COALESCE(SUM(CASE WHEN e.completed = 1 THEN 1 ELSE 0 END), 0) AS completed_plays,
                COALESCE(SUM(e.listened_seconds), 0.0) AS total_listened_seconds,
                MAX(e.started_at) AS last_played_at
             FROM play_events e
             LEFT JOIN client_devices d ON d.device_id = e.device_id
             WHERE (? IS NULL OR e.started_at >= ?)
             GROUP BY COALESCE(e.device_id, e.device_name_snapshot, 'unknown')
             ORDER BY total_listened_seconds DESC, play_count DESC",
        )
        .bind(&since)
        .bind(&since)
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        let limit = recent_limit.clamp(1, 100) as i64;
        let recent_rows = sqlx::query(
            "SELECT e.id, e.song_id, e.song_title, e.song_artist, e.song_album,
                    e.context_kind, e.context_key, e.context_label,
                    e.device_id,
                    COALESCE(NULLIF(d.nickname, ''), d.default_name, e.device_name_snapshot, '未知设备') AS device_name,
                    e.output_target, e.stream_quality,
                    e.started_at, e.ended_at, e.listened_seconds, e.track_duration_seconds,
                    e.completed, e.skipped, e.effective_play
             FROM play_events e
             LEFT JOIN client_devices d ON d.device_id = e.device_id
             WHERE (? IS NULL OR e.started_at >= ?)
             ORDER BY e.started_at DESC, e.id DESC
             LIMIT ?",
        )
        .bind(&since)
        .bind(&since)
        .bind(limit)
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        let top_songs = top_song_rows
            .iter()
            .map(row_to_ranked_song)
            .collect::<MeloResult<Vec<_>>>()?;

        let top_artists = top_artist_rows
            .iter()
            .map(|row| {
                Ok(RankedArtistStat {
                    artist: row.try_get("artist")?,
                    play_count: row.try_get("play_count")?,
                    completed_plays: row.try_get("completed_plays")?,
                    total_listened_seconds: row.try_get("total_listened_seconds")?,
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()
            .map_err(|err| MeloError::Message(err.to_string()))?;

        let top_contexts = top_context_rows
            .iter()
            .map(|row| {
                Ok(RankedContextStat {
                    context_kind: row.try_get("context_kind")?,
                    context_key: row.try_get("context_key")?,
                    context_label: row.try_get("context_label")?,
                    play_count: row.try_get("play_count")?,
                    total_listened_seconds: row.try_get("total_listened_seconds")?,
                    last_played_at: row.try_get("last_played_at")?,
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()
            .map_err(|err| MeloError::Message(err.to_string()))?;

        let devices = device_rows
            .iter()
            .map(|row| {
                Ok(DeviceUsageStat {
                    device_id: row.try_get("device_id")?,
                    device_name: row.try_get("device_name")?,
                    play_count: row.try_get("play_count")?,
                    completed_plays: row.try_get("completed_plays")?,
                    total_listened_seconds: row.try_get("total_listened_seconds")?,
                    last_played_at: row.try_get("last_played_at")?,
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()
            .map_err(|err| MeloError::Message(err.to_string()))?;

        let recent_events = recent_rows
            .iter()
            .map(row_to_play_event)
            .collect::<MeloResult<Vec<_>>>()?;

        Ok(ListeningOverviewResponse {
            range,
            total_plays: agg
                .try_get("total_plays")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            completed_plays: agg
                .try_get("completed_plays")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            skip_count: agg
                .try_get("skip_count")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            total_listened_seconds: agg
                .try_get("total_listened_seconds")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            unique_songs: agg
                .try_get("unique_songs")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            active_days: agg
                .try_get("active_days")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            first_played_at: agg
                .try_get("first_played_at")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            last_played_at: agg
                .try_get("last_played_at")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            top_songs,
            top_artists,
            top_contexts,
            devices,
            recent_events,
        })
    }

    /// 列出全部已登记设备及其收听统计（按最近活跃时间倒序）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<Vec<ClientDeviceItem>>`：设备列表
    pub async fn list_devices(&self) -> MeloResult<Vec<ClientDeviceItem>> {
        let pool = self.pool().await?;
        let rows = sqlx::query(
            "SELECT d.device_id, d.nickname, d.default_name, d.client_kind, d.platform,
                    d.first_seen_at, d.last_seen_at,
                    COALESCE(SUM(CASE WHEN e.effective_play = 1 THEN 1 ELSE 0 END), 0) AS play_count,
                    COALESCE(SUM(CASE WHEN e.completed = 1 THEN 1 ELSE 0 END), 0) AS completed_plays,
                    COALESCE(SUM(e.listened_seconds), 0.0) AS total_listened_seconds
             FROM client_devices d
             LEFT JOIN play_events e ON e.device_id = d.device_id
             GROUP BY d.device_id
             ORDER BY d.last_seen_at DESC, d.first_seen_at DESC",
        )
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        rows.iter()
            .map(row_to_client_device)
            .collect::<MeloResult<Vec<_>>>()
    }

    /// 注册设备或更新自定义设备昵称。
    ///
    /// # 参数
    /// - `input`：设备信息与可选新昵称
    ///
    /// # 返回值
    /// - `MeloResult<ClientDeviceItem>`：更新后的设备条目
    pub async fn upsert_device(&self, input: UpsertDeviceInput) -> MeloResult<ClientDeviceItem> {
        let pool = self.pool().await?;
        let now = now_rfc3339();
        self.upsert_device_with_pool(&pool, input, &now).await
    }

    /// 删除指定设备条目（历史 `play_events` 保留快照名不受影响）。
    ///
    /// # 参数
    /// - `device_id`：设备 ID
    ///
    /// # 返回值
    /// - `MeloResult<bool>`：是否删除成功
    pub async fn delete_device(&self, device_id: &str) -> MeloResult<bool> {
        let trimmed = device_id.trim();
        if trimmed.is_empty() {
            return Err(MeloError::Message("invalid_device_id".to_string()));
        }
        let pool = self.pool().await?;
        let res = sqlx::query("DELETE FROM client_devices WHERE device_id = ?")
            .bind(trimmed)
            .execute(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(res.rows_affected() > 0)
    }

    async fn upsert_device_with_pool(
        &self,
        pool: &SqlitePool,
        input: UpsertDeviceInput,
        seen_at: &str,
    ) -> MeloResult<ClientDeviceItem> {
        let device_id = sanitize_opt_text(Some(&input.device_id), 96)
            .ok_or_else(|| MeloError::Message("invalid_device_id".to_string()))?;
        let default_name = sanitize_opt_text(input.default_name.as_deref(), 120)
            .unwrap_or_else(|| "未命名设备".to_string());
        let client_kind = sanitize_opt_text(input.client_kind.as_deref(), 32)
            .unwrap_or_else(|| "web".to_string());
        let platform = sanitize_opt_text(input.platform.as_deref(), 64);
        let user_agent = sanitize_opt_text(input.user_agent.as_deref(), 320);

        // `nickname` 为 `Some("")` 表示显式清空昵称恢复默认名；`None` 表示保留已有昵称。
        let update_nickname = input.nickname.is_some();
        let next_nickname = input
            .nickname
            .as_deref()
            .and_then(|raw| sanitize_opt_text(Some(raw), 64));

        if update_nickname {
            sqlx::query(
                "INSERT INTO client_devices (
                    device_id, nickname, default_name, client_kind, platform, user_agent, first_seen_at, last_seen_at
                 )
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?)
                 ON CONFLICT(device_id) DO UPDATE SET
                    nickname = excluded.nickname,
                    default_name = COALESCE(NULLIF(excluded.default_name, '未命名设备'), client_devices.default_name),
                    client_kind = COALESCE(NULLIF(excluded.client_kind, ''), client_devices.client_kind),
                    platform = COALESCE(excluded.platform, client_devices.platform),
                    user_agent = COALESCE(excluded.user_agent, client_devices.user_agent),
                    last_seen_at = excluded.last_seen_at",
            )
            .bind(&device_id)
            .bind(&next_nickname)
            .bind(&default_name)
            .bind(&client_kind)
            .bind(&platform)
            .bind(&user_agent)
            .bind(seen_at)
            .bind(seen_at)
            .execute(pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        } else {
            sqlx::query(
                "INSERT INTO client_devices (
                    device_id, nickname, default_name, client_kind, platform, user_agent, first_seen_at, last_seen_at
                 )
                 VALUES (?, NULL, ?, ?, ?, ?, ?, ?)
                 ON CONFLICT(device_id) DO UPDATE SET
                    default_name = COALESCE(NULLIF(excluded.default_name, '未命名设备'), client_devices.default_name),
                    client_kind = COALESCE(NULLIF(excluded.client_kind, ''), client_devices.client_kind),
                    platform = COALESCE(excluded.platform, client_devices.platform),
                    user_agent = COALESCE(excluded.user_agent, client_devices.user_agent),
                    last_seen_at = excluded.last_seen_at",
            )
            .bind(&device_id)
            .bind(&default_name)
            .bind(&client_kind)
            .bind(&platform)
            .bind(&user_agent)
            .bind(seen_at)
            .bind(seen_at)
            .execute(pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        }

        let row = sqlx::query(
            "SELECT d.device_id, d.nickname, d.default_name, d.client_kind, d.platform,
                    d.first_seen_at, d.last_seen_at,
                    COALESCE(SUM(CASE WHEN e.effective_play = 1 THEN 1 ELSE 0 END), 0) AS play_count,
                    COALESCE(SUM(CASE WHEN e.completed = 1 THEN 1 ELSE 0 END), 0) AS completed_plays,
                    COALESCE(SUM(e.listened_seconds), 0.0) AS total_listened_seconds
             FROM client_devices d
             LEFT JOIN play_events e ON e.device_id = d.device_id
             WHERE d.device_id = ?
             GROUP BY d.device_id",
        )
        .bind(&device_id)
        .fetch_one(pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        row_to_client_device(&row)
    }
}

fn now_rfc3339() -> String {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_string())
}

fn sanitize_opt_text(raw: Option<&str>, max_chars: usize) -> Option<String> {
    let trimmed = raw?.trim();
    if trimmed.is_empty() {
        return None;
    }
    let truncated: String = trimmed.chars().take(max_chars).collect();
    Some(truncated)
}

fn row_to_play_event(row: &sqlx::sqlite::SqliteRow) -> MeloResult<PlayEventItem> {
    Ok(PlayEventItem {
        id: row
            .try_get("id")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        song_id: row
            .try_get("song_id")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        song_title: row
            .try_get("song_title")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        song_artist: row
            .try_get("song_artist")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        song_album: row
            .try_get("song_album")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        context_kind: row
            .try_get("context_kind")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        context_key: row
            .try_get("context_key")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        context_label: row
            .try_get("context_label")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        device_id: row
            .try_get("device_id")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        device_name: row
            .try_get("device_name")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        output_target: row
            .try_get("output_target")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        stream_quality: row
            .try_get("stream_quality")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        started_at: row
            .try_get("started_at")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        ended_at: row
            .try_get("ended_at")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        listened_seconds: row
            .try_get("listened_seconds")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        track_duration_seconds: row
            .try_get("track_duration_seconds")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        completed: row
            .try_get::<i64, _>("completed")
            .map_err(|err| MeloError::Message(err.to_string()))?
            != 0,
        skipped: row
            .try_get::<i64, _>("skipped")
            .map_err(|err| MeloError::Message(err.to_string()))?
            != 0,
        effective_play: row
            .try_get::<i64, _>("effective_play")
            .map_err(|err| MeloError::Message(err.to_string()))?
            != 0,
    })
}

fn row_to_ranked_song(row: &sqlx::sqlite::SqliteRow) -> MeloResult<RankedSongStat> {
    Ok(RankedSongStat {
        song_id: row
            .try_get("song_id")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        title: row
            .try_get("title")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        artist: row
            .try_get("artist")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        album: row
            .try_get("album")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        play_count: row
            .try_get("play_count")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        completed_plays: row
            .try_get("completed_plays")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        total_listened_seconds: row
            .try_get("total_listened_seconds")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        last_played_at: row
            .try_get("last_played_at")
            .map_err(|err| MeloError::Message(err.to_string()))?,
    })
}

fn row_to_client_device(row: &sqlx::sqlite::SqliteRow) -> MeloResult<ClientDeviceItem> {
    let nickname: Option<String> = row
        .try_get("nickname")
        .map_err(|err| MeloError::Message(err.to_string()))?;
    let default_name: String = row
        .try_get("default_name")
        .map_err(|err| MeloError::Message(err.to_string()))?;
    let display_name = nickname
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&default_name)
        .to_string();

    Ok(ClientDeviceItem {
        device_id: row
            .try_get("device_id")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        nickname,
        default_name,
        display_name,
        client_kind: row
            .try_get("client_kind")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        platform: row
            .try_get("platform")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        first_seen_at: row
            .try_get("first_seen_at")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        last_seen_at: row
            .try_get("last_seen_at")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        play_count: row
            .try_get("play_count")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        completed_plays: row
            .try_get("completed_plays")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        total_listened_seconds: row
            .try_get("total_listened_seconds")
            .map_err(|err| MeloError::Message(err.to_string()))?,
    })
}

#[cfg(test)]
mod tests;
