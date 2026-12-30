//! 听歌统计子模块共享的数据库错误转换、文本归一化与播放事件行映射工具。

use sqlx::Row;

use crate::core::error::{MeloError, MeloResult};

use super::types::PlayEventItem;

pub(super) fn db_err(err: impl std::fmt::Display) -> MeloError {
    MeloError::Message(err.to_string())
}

pub(super) fn now_rfc3339() -> String {
    crate::core::util::now_rfc3339()
}

pub(super) fn sanitize_opt_text(raw: Option<&str>, max_chars: usize) -> Option<String> {
    let trimmed = raw?.trim();
    if trimmed.is_empty() {
        return None;
    }
    let truncated: String = trimmed.chars().take(max_chars).collect();
    Some(truncated)
}

pub(super) fn row_to_play_event(row: &sqlx::sqlite::SqliteRow) -> MeloResult<PlayEventItem> {
    Ok(PlayEventItem {
        id: row.try_get("id").map_err(db_err)?,
        song_id: row.try_get("song_id").map_err(db_err)?,
        song_title: row.try_get("song_title").map_err(db_err)?,
        song_artist: row.try_get("song_artist").map_err(db_err)?,
        song_album: row.try_get("song_album").map_err(db_err)?,
        context_kind: row.try_get("context_kind").map_err(db_err)?,
        context_key: row.try_get("context_key").map_err(db_err)?,
        context_label: row.try_get("context_label").map_err(db_err)?,
        device_id: row.try_get("device_id").map_err(db_err)?,
        device_name: row.try_get("device_name").map_err(db_err)?,
        output_target: row.try_get("output_target").map_err(db_err)?,
        stream_quality: row.try_get("stream_quality").map_err(db_err)?,
        started_at: row.try_get("started_at").map_err(db_err)?,
        ended_at: row.try_get("ended_at").map_err(db_err)?,
        listened_seconds: row.try_get("listened_seconds").map_err(db_err)?,
        track_duration_seconds: row.try_get("track_duration_seconds").map_err(db_err)?,
        completed: row.try_get::<i64, _>("completed").map_err(db_err)? != 0,
        skipped: row.try_get::<i64, _>("skipped").map_err(db_err)? != 0,
        effective_play: row.try_get::<i64, _>("effective_play").map_err(db_err)? != 0,
    })
}
