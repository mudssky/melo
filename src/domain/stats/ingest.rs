//! 播放事件流水上报、会话原地更新与离线批量幂等补报逻辑。

use sqlx::{Row, SqlitePool};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};

use crate::core::error::{MeloError, MeloResult};
use crate::domain::library::play_history::PlayHistoryRepository;

use super::ListeningStatsService;
use super::helpers::{db_err, now_rfc3339, row_to_play_event, sanitize_opt_text};
use super::types::{
    BatchRecordPlayEventsRequest, BatchRecordPlayEventsResponse, PlayEventItem,
    RecordPlayEventInput, UpsertDeviceInput, classify_play_event,
};

impl ListeningStatsService {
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
        .map_err(db_err)?;

        let Some(song_row) = song_row else {
            return Err(MeloError::Message("song_not_found".to_string()));
        };

        let song_title: String = song_row.try_get("title").map_err(db_err)?;
        let audio_hash: Option<String> = song_row.try_get("audio_hash").map_err(db_err)?;
        let song_artist: Option<String> = song_row.try_get("artist").map_err(db_err)?;
        let song_album: Option<String> = song_row.try_get("album").map_err(db_err)?;
        let db_duration: Option<f64> = song_row.try_get("duration_seconds").map_err(db_err)?;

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
            .map_err(db_err)?
        {
            let prev_started_at: String = existing_row
                .try_get("started_at")
                .map_err(db_err)?;
            let prev_listened: f64 = existing_row
                .try_get("listened_seconds")
                .map_err(db_err)?;
            let prev_duration: Option<f64> = existing_row
                .try_get("track_duration_seconds")
                .map_err(db_err)?;
            let prev_completed = existing_row
                .try_get::<i64, _>("completed")
                .map_err(db_err)?
                != 0;
            let prev_effective = existing_row
                .try_get::<i64, _>("effective_play")
                .map_err(db_err)?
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
            .map_err(db_err)?;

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
            .map_err(db_err)?;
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
        let row = sqlx::query(play_event_select_sql!(
            "WHERE e.client_event_id = ? LIMIT 1"
        ))
        .bind(client_event_id)
        .fetch_optional(pool)
        .await
        .map_err(db_err)?;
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
                    .map_err(db_err)?;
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
                            .map_err(db_err)?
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
}
