//! 曲目标签与自定义字段批量加载、增强 SmartQuery 检索以及音频全字段原子嵌入。

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use sqlx::{Row, Sqlite};

use super::catalog::{get_song_custom_fields, get_song_tags};
use super::types::{EmbedSongAllResult, EnrichedSongItem, EnrichedSongQueryResponse};
use crate::core::config::settings::Settings;
use crate::core::db::connection::connect;
use crate::core::error::{MeloError, MeloResult};
use crate::domain::library::query::{
    SortOrder, TrackSortBy, build_song_order_sql, build_song_search_sql,
};
use crate::domain::library::repository::LibraryRepository;
use crate::domain::library::tag_writer::{EmbeddedTagPatch, write_embedded_tags_atomic};
use crate::domain::playlist::query::SmartQuery;

/// 批量加载一组歌曲的标签名映射。
pub(crate) async fn load_song_tags_map(
    settings: &Settings,
    song_ids: &[i64],
) -> MeloResult<HashMap<i64, Vec<String>>> {
    if song_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let pool = connect(settings).await?;
    let mut map: HashMap<i64, Vec<String>> = HashMap::new();
    for chunk in song_ids.chunks(400) {
        let mut qb = sqlx::QueryBuilder::<Sqlite>::new(
            "SELECT st.song_id, t.name FROM song_tags st \
             INNER JOIN tags t ON t.id = st.tag_id WHERE st.song_id IN (",
        );
        let mut sep = qb.separated(",");
        for id in chunk {
            sep.push_bind(*id);
        }
        qb.push(") ORDER BY LOWER(t.name) ASC");
        let rows = qb
            .build()
            .fetch_all(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        for row in rows {
            let sid: i64 = row
                .try_get("song_id")
                .map_err(|err| MeloError::Message(err.to_string()))?;
            let name: String = row
                .try_get("name")
                .map_err(|err| MeloError::Message(err.to_string()))?;
            map.entry(sid).or_default().push(name);
        }
    }
    Ok(map)
}

/// 批量加载一组歌曲的自定义 KV 字段映射。
pub(crate) async fn load_song_custom_fields_map(
    settings: &Settings,
    song_ids: &[i64],
) -> MeloResult<HashMap<i64, BTreeMap<String, String>>> {
    if song_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let pool = connect(settings).await?;
    let mut map: HashMap<i64, BTreeMap<String, String>> = HashMap::new();
    for chunk in song_ids.chunks(400) {
        let mut qb = sqlx::QueryBuilder::<Sqlite>::new(
            "SELECT song_id, field_key, field_value FROM song_custom_fields WHERE song_id IN (",
        );
        let mut sep = qb.separated(",");
        for id in chunk {
            sep.push_bind(*id);
        }
        qb.push(") ORDER BY field_key ASC");
        let rows = qb
            .build()
            .fetch_all(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        for row in rows {
            let sid: i64 = row
                .try_get("song_id")
                .map_err(|err| MeloError::Message(err.to_string()))?;
            let k: String = row
                .try_get("field_key")
                .map_err(|err| MeloError::Message(err.to_string()))?;
            let v: String = row
                .try_get("field_value")
                .map_err(|err| MeloError::Message(err.to_string()))?;
            map.entry(sid).or_default().insert(k, v);
        }
    }
    Ok(map)
}

/// 执行增强 SmartQuery 检索：返回聚合统计（总数、总时长、平均 BPM）、命中 ID 清单与分页富曲目。
///
/// # 参数
/// - `settings`：全局配置
/// - `raw_query`：SmartQuery 表达式（空字符串匹配全库）
/// - `sort_by`：排序维度
/// - `sort_order`：排序方向
/// - `limit`：返回明细条数上限
/// - `offset`：偏移量
///
/// # 返回值
/// - `MeloResult<EnrichedSongQueryResponse>`：聚合摘要与增强曲目分页结果
pub async fn query_songs_enriched(
    settings: &Settings,
    raw_query: &str,
    sort_by: TrackSortBy,
    sort_order: SortOrder,
    limit: u32,
    offset: u32,
) -> MeloResult<EnrichedSongQueryResponse> {
    let trimmed = raw_query.trim();
    let smart = SmartQuery::parse(trimmed)?;
    let (where_sql, params) = build_song_search_sql(&smart);
    let order_sql = build_song_order_sql(sort_by, sort_order);
    let from_where = format!(
        " FROM songs LEFT JOIN artists ON artists.id = songs.artist_id \
          LEFT JOIN albums ON albums.id = songs.album_id WHERE {where_sql}"
    );

    let pool = connect(settings).await?;

    // 1. 聚合统计（总数、总时长、平均 BPM）
    let stats_sql = format!(
        "SELECT COUNT(*) AS total, \
                COALESCE(SUM(COALESCE(songs.duration_seconds, 0.0)), 0.0) AS total_dur, \
                AVG(CASE WHEN songs.bpm IS NOT NULL AND songs.bpm > 0 THEN songs.bpm END) AS avg_bpm \
         {from_where}"
    );
    let mut stats_q = sqlx::query(sqlx::AssertSqlSafe(stats_sql));
    for p in &params {
        stats_q = stats_q.bind(p);
    }
    let stats_row = stats_q
        .fetch_one(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    let total = stats_row
        .try_get::<i64, _>("total")
        .map_err(|err| MeloError::Message(err.to_string()))? as usize;
    let total_duration_seconds: f64 = stats_row
        .try_get("total_dur")
        .map_err(|err| MeloError::Message(err.to_string()))?;
    let average_bpm = stats_row
        .try_get::<Option<f64>, _>("avg_bpm")
        .map_err(|err| MeloError::Message(err.to_string()))?
        .filter(|v| v.is_finite() && *v > 0.0)
        .map(|v| v.round() as u32);

    // 2. 命中 ID 列表（最多 2000 条，便于前端一键拉起整批临时队列或随机打乱播放）
    let ids_sql = format!("SELECT songs.id {from_where} ORDER BY {order_sql} LIMIT 2000");
    let mut ids_q = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(ids_sql));
    for p in &params {
        ids_q = ids_q.bind(p);
    }
    let matched_song_ids = ids_q
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

    // 3. 当前页明细
    let page_sql = format!(
        "SELECT songs.id, songs.title, artists.name AS artist, albums.title AS album, \
                COALESCE(songs.year, albums.year) AS effective_year, songs.genre, \
                songs.bpm, songs.language, songs.grouping, songs.composer, songs.lyricist, \
                songs.arranger, songs.comment, songs.format, songs.duration_seconds, \
                songs.lyrics_source_kind, songs.is_favorite, songs.rating, \
                songs.path, songs.relative_path \
         {from_where} ORDER BY {order_sql} LIMIT ? OFFSET ?"
    );
    let mut page_q = sqlx::query(sqlx::AssertSqlSafe(page_sql));
    for p in &params {
        page_q = page_q.bind(p);
    }
    let rows = page_q
        .bind(i64::from(limit.clamp(1, 500)))
        .bind(i64::from(offset))
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

    let page_ids: Vec<i64> = rows
        .iter()
        .filter_map(|r| r.try_get::<i64, _>("id").ok())
        .collect();
    let mut tags_map = load_song_tags_map(settings, &page_ids).await?;
    let mut fields_map = load_song_custom_fields_map(settings, &page_ids).await?;

    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let id: i64 = row
            .try_get("id")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        items.push(EnrichedSongItem {
            id,
            title: row
                .try_get("title")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            artist: row
                .try_get("artist")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            album: row
                .try_get("album")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            year: row
                .try_get::<Option<i64>, _>("effective_year")
                .map_err(|err| MeloError::Message(err.to_string()))?
                .and_then(|v| i32::try_from(v).ok()),
            genre: row
                .try_get("genre")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            bpm: row
                .try_get::<Option<i64>, _>("bpm")
                .map_err(|err| MeloError::Message(err.to_string()))?
                .and_then(|v| u32::try_from(v).ok()),
            language: row
                .try_get("language")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            grouping: row
                .try_get("grouping")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            composer: row
                .try_get("composer")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            lyricist: row
                .try_get("lyricist")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            arranger: row
                .try_get("arranger")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            comment: row
                .try_get("comment")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            format: row
                .try_get("format")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            duration_seconds: row
                .try_get("duration_seconds")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            lyrics_source_kind: row
                .try_get("lyrics_source_kind")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            is_favorite: row
                .try_get::<i64, _>("is_favorite")
                .map_err(|err| MeloError::Message(err.to_string()))?
                != 0,
            rating: u8::try_from(
                row.try_get::<i64, _>("rating")
                    .map_err(|err| MeloError::Message(err.to_string()))?,
            )
            .unwrap_or(0),
            path: row
                .try_get("path")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            relative_path: row
                .try_get("relative_path")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            tags: tags_map.remove(&id).unwrap_or_default(),
            custom_fields: fields_map.remove(&id).unwrap_or_default(),
        });
    }

    Ok(EnrichedSongQueryResponse {
        query: trimmed.to_string(),
        total,
        total_duration_seconds,
        average_bpm,
        matched_song_ids,
        items,
    })
}

/// 将单首曲目在 SQLite 中的全部标准扩展字段、自定义标签与自定义 KV 字段原子嵌入音频文件本体。
///
/// 严格受 `LibraryRepository::resolve_path_read_only` 统一只读真源保护。
///
/// # 参数
/// - `settings`：全局配置
/// - `song_id`：目标歌曲 ID
///
/// # 返回值
/// - `MeloResult<EmbedSongAllResult>`：嵌入结果摘要
pub async fn embed_song_all_to_audio(
    settings: &Settings,
    song_id: i64,
) -> MeloResult<EmbedSongAllResult> {
    let pool = connect(settings).await?;
    let row = sqlx::query(
        "SELECT s.path, s.title, ar.name AS artist, al.title AS album, aar.name AS album_artist,
                COALESCE(s.year, al.year) AS effective_year, s.genre, s.track_no, s.disc_no,
                s.bpm, s.language, s.grouping, s.comment, s.composer, s.lyricist, s.arranger,
                s.compilation, s.musicbrainz_track_id, s.isrc
         FROM songs s
         LEFT JOIN artists ar ON ar.id = s.artist_id
         LEFT JOIN albums al ON al.id = s.album_id
         LEFT JOIN artists aar ON aar.id = al.album_artist_id
         WHERE s.id = ? LIMIT 1",
    )
    .bind(song_id)
    .fetch_optional(&pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?
    .ok_or(MeloError::SongNotFound(song_id))?;

    let path_str: String = row
        .try_get("path")
        .map_err(|err| MeloError::Message(err.to_string()))?;
    let repo = LibraryRepository::new(settings.clone());
    let read_only = repo.resolve_path_read_only(Path::new(&path_str)).await?;
    if read_only {
        return Err(MeloError::LibraryReadOnly);
    }

    let tags: Vec<String> = get_song_tags(settings, song_id)
        .await?
        .into_iter()
        .map(|t| t.name)
        .collect();
    let custom_fields: BTreeMap<String, String> = get_song_custom_fields(settings, song_id)
        .await?
        .into_iter()
        .map(|f| (f.key, f.value))
        .collect();

    let patch = EmbeddedTagPatch {
        title: Some(
            row.try_get("title")
                .map_err(|err| MeloError::Message(err.to_string()))?,
        ),
        artist: row
            .try_get("artist")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        album: row
            .try_get("album")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        album_artist: row
            .try_get("album_artist")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        year: row
            .try_get::<Option<i64>, _>("effective_year")
            .map_err(|err| MeloError::Message(err.to_string()))?
            .and_then(|v| i32::try_from(v).ok()),
        genre: Some(
            row.try_get::<Option<String>, _>("genre")
                .map_err(|err| MeloError::Message(err.to_string()))?
                .unwrap_or_default(),
        ),
        track_no: row
            .try_get::<Option<i64>, _>("track_no")
            .map_err(|err| MeloError::Message(err.to_string()))?
            .and_then(|v| u32::try_from(v).ok()),
        disc_no: row
            .try_get::<Option<i64>, _>("disc_no")
            .map_err(|err| MeloError::Message(err.to_string()))?
            .and_then(|v| u32::try_from(v).ok()),
        bpm: Some(
            row.try_get::<Option<i64>, _>("bpm")
                .map_err(|err| MeloError::Message(err.to_string()))?
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or(0),
        ),
        language: Some(
            row.try_get::<Option<String>, _>("language")
                .map_err(|err| MeloError::Message(err.to_string()))?
                .unwrap_or_default(),
        ),
        grouping: Some(
            row.try_get::<Option<String>, _>("grouping")
                .map_err(|err| MeloError::Message(err.to_string()))?
                .unwrap_or_default(),
        ),
        comment: Some(
            row.try_get::<Option<String>, _>("comment")
                .map_err(|err| MeloError::Message(err.to_string()))?
                .unwrap_or_default(),
        ),
        composer: Some(
            row.try_get::<Option<String>, _>("composer")
                .map_err(|err| MeloError::Message(err.to_string()))?
                .unwrap_or_default(),
        ),
        lyricist: Some(
            row.try_get::<Option<String>, _>("lyricist")
                .map_err(|err| MeloError::Message(err.to_string()))?
                .unwrap_or_default(),
        ),
        arranger: Some(
            row.try_get::<Option<String>, _>("arranger")
                .map_err(|err| MeloError::Message(err.to_string()))?
                .unwrap_or_default(),
        ),
        compilation: Some(
            row.try_get::<i64, _>("compilation")
                .map_err(|err| MeloError::Message(err.to_string()))?
                != 0,
        ),
        musicbrainz_track_id: Some(
            row.try_get::<Option<String>, _>("musicbrainz_track_id")
                .map_err(|err| MeloError::Message(err.to_string()))?
                .unwrap_or_default(),
        ),
        isrc: Some(
            row.try_get::<Option<String>, _>("isrc")
                .map_err(|err| MeloError::Message(err.to_string()))?
                .unwrap_or_default(),
        ),
        melo_tags: Some(tags.clone()),
        melo_custom_fields: Some(custom_fields.clone()),
        ..Default::default()
    };

    let path_for_write = std::path::PathBuf::from(&path_str);
    tokio::task::spawn_blocking(move || write_embedded_tags_atomic(&path_for_write, &patch, false))
        .await
        .map_err(|err| MeloError::Message(err.to_string()))??;

    // 同步文件 mtime/size/scan_fingerprint 防止下次扫描误以为外部变更
    if let Ok(stats) = LibraryRepository::file_stats(Path::new(&path_str)) {
        let now = crate::core::db::now_text();
        sqlx::query(
            "UPDATE songs SET file_size = ?, file_mtime = ?, scan_fingerprint = ?, updated_at = ? WHERE id = ?",
        )
        .bind(stats.size)
        .bind(stats.mtime)
        .bind(stats.fingerprint)
        .bind(&now)
        .bind(song_id)
        .execute(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    }

    Ok(EmbedSongAllResult {
        song_id,
        path: path_str,
        embedded_tag_count: tags.len(),
        embedded_field_count: custom_fields.len(),
    })
}
