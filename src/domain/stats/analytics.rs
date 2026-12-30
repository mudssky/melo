//! 单曲听歌足迹、歌单/文件夹/专辑上下文统计与全局听歌画像聚合查询。

use std::collections::HashSet;

use sqlx::Row;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::core::error::{MeloError, MeloResult};

use super::ListeningStatsService;
use super::helpers::{db_err, row_to_play_event};
use super::types::{
    ContextStatsResponse, DeviceUsageStat, ListeningOverviewResponse, RankedArtistStat,
    RankedContextStat, RankedSongStat, SongStatsResponse, StatsTimeRange,
};

impl ListeningStatsService {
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
        .map_err(db_err)?;

        let Some(song_row) = song_row else {
            return Err(MeloError::Message("song_not_found".to_string()));
        };

        let title: String = song_row.try_get("title").map_err(db_err)?;
        let audio_hash: Option<String> = song_row.try_get("audio_hash").map_err(db_err)?;
        let artist: Option<String> = song_row.try_get("artist").map_err(db_err)?;
        let album: Option<String> = song_row.try_get("album").map_err(db_err)?;
        let duration_seconds: Option<f64> = song_row.try_get("duration_seconds").map_err(db_err)?;
        let added_at: Option<String> = song_row.try_get("added_at").map_err(db_err)?;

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
        .map_err(db_err)?;

        let total_plays: i64 = agg.try_get("total_plays").map_err(db_err)?;
        let completed_plays: i64 = agg.try_get("completed_plays").map_err(db_err)?;
        let this_year_plays: i64 = agg.try_get("this_year_plays").map_err(db_err)?;
        let this_year_completed_plays: i64 =
            agg.try_get("this_year_completed_plays").map_err(db_err)?;
        let last_30d_plays: i64 = agg.try_get("last_30d_plays").map_err(db_err)?;
        let total_listened_seconds: f64 = agg.try_get("total_listened_seconds").map_err(db_err)?;
        let skip_count: i64 = agg.try_get("skip_count").map_err(db_err)?;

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
        .map_err(db_err)?;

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
        .map_err(db_err)?;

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
        let event_rows = sqlx::query(play_event_select_sql!(
            "WHERE e.song_id = ?
                OR (? IS NOT NULL AND e.audio_hash = ?)
             ORDER BY e.started_at DESC, e.id DESC
             LIMIT ?"
        ))
        .bind(song_id)
        .bind(&audio_hash)
        .bind(&audio_hash)
        .bind(limit)
        .fetch_all(&pool)
        .await
        .map_err(db_err)?;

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
        .map_err(db_err)?;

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
        let ids_json = serde_json::to_string(&unique_ids).map_err(db_err)?;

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
        .map_err(db_err)?;

        let heard_tracks: i64 = agg.try_get("heard_tracks").map_err(db_err)?;
        let total_plays: i64 = agg.try_get("total_plays").map_err(db_err)?;
        let completed_plays: i64 = agg.try_get("completed_plays").map_err(db_err)?;
        let total_listened_seconds: f64 = agg.try_get("total_listened_seconds").map_err(db_err)?;
        let last_played_at: Option<String> = agg.try_get("last_played_at").map_err(db_err)?;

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
        .map_err(db_err)?;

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
        .map_err(db_err)?;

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
        .map_err(db_err)?;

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
        .map_err(db_err)?;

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
        .map_err(db_err)?;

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
        .map_err(db_err)?;

        let limit = recent_limit.clamp(1, 100) as i64;
        let recent_rows = sqlx::query(play_event_select_sql!(
            "WHERE (? IS NULL OR e.started_at >= ?)
             ORDER BY e.started_at DESC, e.id DESC
             LIMIT ?"
        ))
        .bind(&since)
        .bind(&since)
        .bind(limit)
        .fetch_all(&pool)
        .await
        .map_err(db_err)?;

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
            .map_err(db_err)?;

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
            .map_err(db_err)?;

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
            .map_err(db_err)?;

        let recent_events = recent_rows
            .iter()
            .map(row_to_play_event)
            .collect::<MeloResult<Vec<_>>>()?;

        Ok(ListeningOverviewResponse {
            range,
            total_plays: agg.try_get("total_plays").map_err(db_err)?,
            completed_plays: agg.try_get("completed_plays").map_err(db_err)?,
            skip_count: agg.try_get("skip_count").map_err(db_err)?,
            total_listened_seconds: agg.try_get("total_listened_seconds").map_err(db_err)?,
            unique_songs: agg.try_get("unique_songs").map_err(db_err)?,
            active_days: agg.try_get("active_days").map_err(db_err)?,
            first_played_at: agg.try_get("first_played_at").map_err(db_err)?,
            last_played_at: agg.try_get("last_played_at").map_err(db_err)?,
            top_songs,
            top_artists,
            top_contexts,
            devices,
            recent_events,
        })
    }
}

fn row_to_ranked_song(row: &sqlx::sqlite::SqliteRow) -> MeloResult<RankedSongStat> {
    Ok(RankedSongStat {
        song_id: row.try_get("song_id").map_err(db_err)?,
        title: row.try_get("title").map_err(db_err)?,
        artist: row.try_get("artist").map_err(db_err)?,
        album: row.try_get("album").map_err(db_err)?,
        play_count: row.try_get("play_count").map_err(db_err)?,
        completed_plays: row.try_get("completed_plays").map_err(db_err)?,
        total_listened_seconds: row.try_get("total_listened_seconds").map_err(db_err)?,
        last_played_at: row.try_get("last_played_at").map_err(db_err)?,
    })
}
