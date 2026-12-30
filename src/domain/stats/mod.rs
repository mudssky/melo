use sqlx::SqlitePool;

use crate::core::config::settings::Settings;
use crate::core::db::connection::connect;
use crate::core::error::MeloResult;

/// `play_events LEFT JOIN client_devices` 通用 19 列静态 SQL 拼接宏，确保编译期 `&'static str` 零分配且字段一致。
macro_rules! play_event_select_sql {
    ($tail:literal) => {
        concat!(
            "SELECT e.id, e.song_id, e.song_title, e.song_artist, e.song_album,
                    e.context_kind, e.context_key, e.context_label,
                    e.device_id,
                    COALESCE(NULLIF(TRIM(d.nickname), ''), d.default_name, e.device_name_snapshot, '未知设备') AS device_name,
                    e.output_target, e.stream_quality,
                    e.started_at, e.ended_at, e.listened_seconds, e.track_duration_seconds,
                    e.completed, e.skipped, e.effective_play
             FROM play_events e
             LEFT JOIN client_devices d ON d.device_id = e.device_id ",
            $tail
        )
    };
}

mod analytics;
mod devices;
mod helpers;
mod ingest;
mod types;

pub use types::{
    BatchOfflinePlayEventItem, BatchRecordPlayEventsRequest, BatchRecordPlayEventsResponse,
    COMPLETED_PLAY_MIN_RATIO, ClientDeviceItem, ContextStatsResponse, DeviceUsageStat,
    EFFECTIVE_PLAY_MIN_RATIO, EFFECTIVE_PLAY_MIN_SECONDS, ListeningOverviewResponse,
    PlayEventClassification, PlayEventItem, RankedArtistStat, RankedContextStat, RankedSongStat,
    RecordPlayEventInput, SKIPPED_MAX_SECONDS, SongStatsResponse, StatsTimeRange,
    UpsertDeviceInput, classify_play_event,
};

/// 听歌统计与多设备仓储服务（基于 `sqlx` SQLite）。
#[derive(Clone)]
pub struct ListeningStatsService {
    pub(super) settings: Settings,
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

    pub(super) async fn pool(&self) -> MeloResult<SqlitePool> {
        connect(&self.settings).await
    }
}

#[cfg(test)]
mod tests;
