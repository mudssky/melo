//! 按 SmartQuery 或显式曲目 ID 列表批量预览、修改曲目元数据/标签/自定义字段并可选写回音频。

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use sqlx::Row;

use super::catalog::ensure_tag_in_tx;
use super::query_embed::{
    embed_song_all_to_audio, load_song_custom_fields_map, load_song_tags_map,
};
use super::types::{
    ModifySongDiffItem, ModifySongsRequest, ModifySongsResponse, normalize_custom_field_key,
    normalize_tag_name,
};
use crate::core::config::settings::Settings;
use crate::core::db::connection::connect;
use crate::core::error::{MeloError, MeloResult};
use crate::domain::library::query::build_song_search_sql;
use crate::domain::library::repository::LibraryRepository;
use crate::domain::playlist::query::SmartQuery;

/// 解析 `set_fields` 中的支持字段名校验。
const ALLOWED_MODIFY_STANDARD_FIELDS: [&str; 15] = [
    "title",
    "artist",
    "album",
    "genre",
    "year",
    "bpm",
    "language",
    "grouping",
    "comment",
    "composer",
    "lyricist",
    "arranger",
    "compilation",
    "musicbrainz_track_id",
    "isrc",
];

/// 按 SmartQuery 或显式歌曲 ID 列表批量预览/修改标准字段、自定义标签与自定义 KV 字段（支持 `--embed` 原子写回音频）。
///
/// # 参数
/// - `settings`：全局配置
/// - `req`：批量修改请求
///
/// # 返回值
/// - `MeloResult<ModifySongsResponse>`：演练 Diff 或执行结果摘要
pub async fn modify_library_songs(
    settings: &Settings,
    req: &ModifySongsRequest,
) -> MeloResult<ModifySongsResponse> {
    let has_query = req
        .query
        .as_deref()
        .map(str::trim)
        .is_some_and(|s| !s.is_empty());
    let has_ids = req.song_ids.as_ref().is_some_and(|ids| !ids.is_empty());
    if !has_query && !has_ids {
        return Err(MeloError::Message(
            "invalid_modify_request: query or song_ids is required".to_string(),
        ));
    }

    // 校验标准字段键与数值格式
    let mut normalized_std: BTreeMap<String, String> = BTreeMap::new();
    for (k, v) in &req.set_fields {
        let key = k.trim().to_ascii_lowercase();
        let canonical = match key.as_str() {
            "lang" => "language",
            other => other,
        };
        if !ALLOWED_MODIFY_STANDARD_FIELDS.contains(&canonical) {
            return Err(MeloError::Message(format!(
                "invalid_modify_field: unsupported field `{k}`"
            )));
        }
        let val = v.trim();
        if canonical == "year" && !val.is_empty() && val.parse::<i32>().is_err() {
            return Err(MeloError::Message(format!(
                "invalid_modify_field: invalid year `{val}`"
            )));
        }
        if canonical == "bpm" && !val.is_empty() && val.parse::<u32>().is_err() {
            return Err(MeloError::Message(format!(
                "invalid_modify_field: invalid bpm `{val}`"
            )));
        }
        normalized_std.insert(canonical.to_string(), val.to_string());
    }

    let mut normalized_custom_set: BTreeMap<String, String> = BTreeMap::new();
    for (k, v) in &req.set_custom_fields {
        let key = normalize_custom_field_key(k)?;
        normalized_custom_set.insert(key, v.trim().to_string());
    }
    let mut normalized_custom_unset: Vec<String> = Vec::new();
    for k in &req.unset_custom_fields {
        normalized_custom_unset.push(normalize_custom_field_key(k)?);
    }

    let mut normalized_add_tags: Vec<(String, String)> = Vec::new();
    for raw in &req.add_tags {
        if raw.trim().is_empty() {
            continue;
        }
        normalized_add_tags.push(normalize_tag_name(raw)?);
    }
    let mut normalized_remove_tags: Vec<String> = Vec::new();
    for raw in &req.remove_tags {
        if raw.trim().is_empty() {
            continue;
        }
        let (_, norm) = normalize_tag_name(raw)?;
        normalized_remove_tags.push(norm);
    }

    // 定位命中曲目 ID 集合
    let mut target_ids: BTreeSet<i64> = BTreeSet::new();
    if let Some(ids) = &req.song_ids {
        for &id in ids {
            target_ids.insert(id);
        }
    }
    if has_query {
        let q = req.query.as_deref().unwrap_or("");
        let smart = SmartQuery::parse(q)?;
        let (where_sql, params) = build_song_search_sql(&smart);
        let pool = connect(settings).await?;
        let sql = format!(
            "SELECT songs.id FROM songs LEFT JOIN artists ON artists.id = songs.artist_id \
             LEFT JOIN albums ON albums.id = songs.album_id WHERE {where_sql} ORDER BY songs.id ASC"
        );
        let mut stmt = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(sql));
        for p in params {
            stmt = stmt.bind(p);
        }
        let queried = stmt
            .fetch_all(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        if has_ids {
            let qset: BTreeSet<i64> = queried.into_iter().collect();
            target_ids.retain(|id| qset.contains(id));
        } else {
            target_ids.extend(queried);
        }
    }

    let ordered_ids: Vec<i64> = target_ids.into_iter().collect();
    if ordered_ids.is_empty() {
        return Ok(ModifySongsResponse {
            dry_run: req.dry_run,
            matched_songs: 0,
            changed_songs: 0,
            embedded_songs: 0,
            read_only_blocked_count: 0,
            failed_songs: 0,
            items: Vec::new(),
        });
    }

    let pool = connect(settings).await?;
    let repo = LibraryRepository::new(settings.clone());
    let tags_map = load_song_tags_map(settings, &ordered_ids).await?;
    let fields_map = load_song_custom_fields_map(settings, &ordered_ids).await?;
    let limit = req.limit.unwrap_or(200).max(1);

    let mut items = Vec::new();
    let mut changed_songs = 0usize;
    let mut embedded_songs = 0usize;
    let mut read_only_blocked_count = 0usize;
    let mut failed_songs = 0usize;

    for &song_id in &ordered_ids {
        let Some(row) = sqlx::query(
            "SELECT s.id, s.title, s.path, s.relative_path, ar.name AS artist, al.title AS album,
                    s.genre, s.year, s.bpm, s.language, s.grouping, s.comment, s.composer,
                    s.lyricist, s.arranger, s.compilation, s.musicbrainz_track_id, s.isrc
             FROM songs s
             LEFT JOIN artists ar ON ar.id = s.artist_id
             LEFT JOIN albums al ON al.id = s.album_id
             WHERE s.id = ? LIMIT 1",
        )
        .bind(song_id)
        .fetch_optional(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?
        else {
            continue;
        };

        let cur_title: String = row
            .try_get("title")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let cur_path: String = row
            .try_get("path")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let cur_rel: Option<String> = row
            .try_get("relative_path")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let cur_artist: Option<String> = row
            .try_get("artist")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let cur_album: Option<String> = row
            .try_get("album")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let cur_genre: Option<String> = row
            .try_get("genre")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let cur_year: Option<i64> = row
            .try_get("year")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let cur_bpm: Option<i64> = row
            .try_get("bpm")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let cur_lang: Option<String> = row
            .try_get("language")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let cur_grouping: Option<String> = row
            .try_get("grouping")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let cur_comment: Option<String> = row
            .try_get("comment")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let cur_composer: Option<String> = row
            .try_get("composer")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let cur_lyricist: Option<String> = row
            .try_get("lyricist")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let cur_arranger: Option<String> = row
            .try_get("arranger")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let cur_comp: i64 = row
            .try_get("compilation")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let cur_mbid: Option<String> = row
            .try_get("musicbrainz_track_id")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let cur_isrc: Option<String> = row
            .try_get("isrc")
            .map_err(|err| MeloError::Message(err.to_string()))?;

        let mut changes = Vec::new();
        for (k, new_val) in &normalized_std {
            let old_val = match k.as_str() {
                "title" => cur_title.clone(),
                "artist" => cur_artist.clone().unwrap_or_default(),
                "album" => cur_album.clone().unwrap_or_default(),
                "genre" => cur_genre.clone().unwrap_or_default(),
                "year" => cur_year.map(|v| v.to_string()).unwrap_or_default(),
                "bpm" => cur_bpm.map(|v| v.to_string()).unwrap_or_default(),
                "language" => cur_lang.clone().unwrap_or_default(),
                "grouping" => cur_grouping.clone().unwrap_or_default(),
                "comment" => cur_comment.clone().unwrap_or_default(),
                "composer" => cur_composer.clone().unwrap_or_default(),
                "lyricist" => cur_lyricist.clone().unwrap_or_default(),
                "arranger" => cur_arranger.clone().unwrap_or_default(),
                "compilation" => (if cur_comp != 0 { "1" } else { "0" }).to_string(),
                "musicbrainz_track_id" => cur_mbid.clone().unwrap_or_default(),
                "isrc" => cur_isrc.clone().unwrap_or_default(),
                _ => String::new(),
            };
            if old_val != *new_val {
                changes.push(format!("{k}: \"{old_val}\" -> \"{new_val}\""));
            }
        }

        let cur_tags = tags_map.get(&song_id).cloned().unwrap_or_default();
        let cur_tag_norms: BTreeSet<String> = cur_tags.iter().map(|t| t.to_lowercase()).collect();
        for (disp, norm) in &normalized_add_tags {
            if !cur_tag_norms.contains(norm) {
                changes.push(format!("+tag:{disp}"));
            }
        }
        for norm in &normalized_remove_tags {
            if cur_tag_norms.contains(norm) {
                changes.push(format!("-tag:{norm}"));
            }
        }

        let cur_fields = fields_map.get(&song_id).cloned().unwrap_or_default();
        for (k, v) in &normalized_custom_set {
            if cur_fields.get(k).map(String::as_str) != Some(v.as_str()) {
                changes.push(format!(
                    "field.{k}: \"{}\" -> \"{v}\"",
                    cur_fields.get(k).map(String::as_str).unwrap_or("")
                ));
            }
        }
        for k in &normalized_custom_unset {
            if cur_fields.contains_key(k) {
                changes.push(format!("-field.{k}"));
            }
        }

        if changes.is_empty() && !req.embed {
            continue;
        }

        let read_only_blocked = if req.embed {
            repo.resolve_path_read_only(Path::new(&cur_path)).await?
        } else {
            false
        };
        if read_only_blocked {
            read_only_blocked_count += 1;
        }

        let mut embedded = false;
        let mut err_msg = None;

        if !req.dry_run {
            let now = crate::core::db::now_text();
            let mut tx = pool
                .begin_with("BEGIN IMMEDIATE")
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;

            // 更新标准字段（含 artist / album 外键维护）
            if !normalized_std.is_empty() {
                let next_title = normalized_std
                    .get("title")
                    .filter(|s| !s.is_empty())
                    .cloned()
                    .unwrap_or_else(|| cur_title.clone());
                let next_genre = normalized_std
                    .get("genre")
                    .map(|s| (!s.is_empty()).then(|| s.clone()))
                    .unwrap_or(cur_genre.clone());
                let next_year = normalized_std
                    .get("year")
                    .map(|s| s.parse::<i64>().ok())
                    .unwrap_or(cur_year);
                let next_bpm = normalized_std
                    .get("bpm")
                    .map(|s| s.parse::<i64>().ok())
                    .unwrap_or(cur_bpm);
                let next_lang = normalized_std
                    .get("language")
                    .map(|s| (!s.is_empty()).then(|| s.clone()))
                    .unwrap_or(cur_lang.clone());
                let next_grouping = normalized_std
                    .get("grouping")
                    .map(|s| (!s.is_empty()).then(|| s.clone()))
                    .unwrap_or(cur_grouping.clone());
                let next_comment = normalized_std
                    .get("comment")
                    .map(|s| (!s.is_empty()).then(|| s.clone()))
                    .unwrap_or(cur_comment.clone());
                let next_composer = normalized_std
                    .get("composer")
                    .map(|s| (!s.is_empty()).then(|| s.clone()))
                    .unwrap_or(cur_composer.clone());
                let next_lyricist = normalized_std
                    .get("lyricist")
                    .map(|s| (!s.is_empty()).then(|| s.clone()))
                    .unwrap_or(cur_lyricist.clone());
                let next_arranger = normalized_std
                    .get("arranger")
                    .map(|s| (!s.is_empty()).then(|| s.clone()))
                    .unwrap_or(cur_arranger.clone());
                let next_comp = normalized_std
                    .get("compilation")
                    .map(|s| {
                        if matches!(s.to_ascii_lowercase().as_str(), "1" | "true" | "yes") {
                            1i64
                        } else {
                            0i64
                        }
                    })
                    .unwrap_or(cur_comp);
                let next_mbid = normalized_std
                    .get("musicbrainz_track_id")
                    .map(|s| (!s.is_empty()).then(|| s.clone()))
                    .unwrap_or(cur_mbid.clone());
                let next_isrc = normalized_std
                    .get("isrc")
                    .map(|s| (!s.is_empty()).then(|| s.clone()))
                    .unwrap_or(cur_isrc.clone());

                sqlx::query(
                    "UPDATE songs
                     SET title = ?, genre = ?, year = ?, bpm = ?, language = ?, grouping = ?,
                         comment = ?, composer = ?, lyricist = ?, arranger = ?, compilation = ?,
                         musicbrainz_track_id = ?, isrc = ?, updated_at = ?
                     WHERE id = ?",
                )
                .bind(&next_title)
                .bind(&next_genre)
                .bind(next_year)
                .bind(next_bpm)
                .bind(&next_lang)
                .bind(&next_grouping)
                .bind(&next_comment)
                .bind(&next_composer)
                .bind(&next_lyricist)
                .bind(&next_arranger)
                .bind(next_comp)
                .bind(&next_mbid)
                .bind(&next_isrc)
                .bind(&now)
                .bind(song_id)
                .execute(&mut *tx)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;

                if let Some(artist_name) = normalized_std.get("artist") {
                    if artist_name.is_empty() {
                        sqlx::query("UPDATE songs SET artist_id = NULL WHERE id = ?")
                            .bind(song_id)
                            .execute(&mut *tx)
                            .await
                            .map_err(|err| MeloError::Message(err.to_string()))?;
                    } else {
                        let artist_id: i64 = sqlx::query_scalar(
                            "INSERT INTO artists (name, sort_name, search_name, created_at, updated_at)
                             VALUES (?, ?, ?, ?, ?)
                             ON CONFLICT(name) DO UPDATE SET updated_at = excluded.updated_at
                             RETURNING id",
                        )
                        .bind(artist_name)
                        .bind(artist_name)
                        .bind(artist_name.to_lowercase())
                        .bind(&now)
                        .bind(&now)
                        .fetch_one(&mut *tx)
                        .await
                        .map_err(|err| MeloError::Message(err.to_string()))?;
                        sqlx::query("UPDATE songs SET artist_id = ? WHERE id = ?")
                            .bind(artist_id)
                            .bind(song_id)
                            .execute(&mut *tx)
                            .await
                            .map_err(|err| MeloError::Message(err.to_string()))?;
                    }
                }

                if let Some(album_title) = normalized_std.get("album") {
                    if album_title.is_empty() {
                        sqlx::query("UPDATE songs SET album_id = NULL WHERE id = ?")
                            .bind(song_id)
                            .execute(&mut *tx)
                            .await
                            .map_err(|err| MeloError::Message(err.to_string()))?;
                    } else {
                        let existing_album = sqlx::query_scalar::<_, i64>(
                            "SELECT id FROM albums WHERE title = ? LIMIT 1",
                        )
                        .bind(album_title)
                        .fetch_optional(&mut *tx)
                        .await
                        .map_err(|err| MeloError::Message(err.to_string()))?;
                        let album_id = match existing_album {
                            Some(id) => id,
                            None => sqlx::query_scalar(
                                "INSERT INTO albums (title, created_at, updated_at) VALUES (?, ?, ?) RETURNING id",
                            )
                            .bind(album_title)
                            .bind(&now)
                            .bind(&now)
                            .fetch_one(&mut *tx)
                            .await
                            .map_err(|err| MeloError::Message(err.to_string()))?,
                        };
                        sqlx::query("UPDATE songs SET album_id = ? WHERE id = ?")
                            .bind(album_id)
                            .bind(song_id)
                            .execute(&mut *tx)
                            .await
                            .map_err(|err| MeloError::Message(err.to_string()))?;
                    }
                }
            }

            // 更新标签
            for (disp, _) in &normalized_add_tags {
                let (tag_id, _) = ensure_tag_in_tx(&mut tx, disp, &now).await?;
                sqlx::query(
                    "INSERT OR IGNORE INTO song_tags (song_id, tag_id, created_at) VALUES (?, ?, ?)",
                )
                .bind(song_id)
                .bind(tag_id)
                .bind(&now)
                .execute(&mut *tx)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
            }
            for norm in &normalized_remove_tags {
                sqlx::query(
                    "DELETE FROM song_tags WHERE song_id = ? AND tag_id IN (SELECT id FROM tags WHERE normalized_name = ?)",
                )
                .bind(song_id)
                .bind(norm)
                .execute(&mut *tx)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
            }

            // 更新自定义 KV 字段
            for (k, v) in &normalized_custom_set {
                if v.is_empty() {
                    sqlx::query(
                        "DELETE FROM song_custom_fields WHERE song_id = ? AND field_key = ?",
                    )
                    .bind(song_id)
                    .bind(k)
                    .execute(&mut *tx)
                    .await
                    .map_err(|err| MeloError::Message(err.to_string()))?;
                } else {
                    sqlx::query(
                        "INSERT INTO song_custom_fields (song_id, field_key, field_value, source, updated_at)
                         VALUES (?, ?, ?, 'manual', ?)
                         ON CONFLICT(song_id, field_key) DO UPDATE SET
                           field_value = excluded.field_value,
                           source = 'manual',
                           updated_at = excluded.updated_at",
                    )
                    .bind(song_id)
                    .bind(k)
                    .bind(v)
                    .bind(&now)
                    .execute(&mut *tx)
                    .await
                    .map_err(|err| MeloError::Message(err.to_string()))?;
                }
            }
            for k in &normalized_custom_unset {
                sqlx::query("DELETE FROM song_custom_fields WHERE song_id = ? AND field_key = ?")
                    .bind(song_id)
                    .bind(k)
                    .execute(&mut *tx)
                    .await
                    .map_err(|err| MeloError::Message(err.to_string()))?;
            }

            tx.commit()
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;

            // 若请求嵌入音频，则在非只读前提下原子写回全部字段
            if req.embed {
                if read_only_blocked {
                    err_msg = Some("library_read_only".to_string());
                } else {
                    match embed_song_all_to_audio(settings, song_id).await {
                        Ok(_) => {
                            embedded = true;
                            embedded_songs += 1;
                        }
                        Err(e) => {
                            failed_songs += 1;
                            err_msg = Some(e.to_string());
                        }
                    }
                }
            }
        }

        changed_songs += 1;
        if items.len() < limit {
            items.push(ModifySongDiffItem {
                song_id,
                title: cur_title,
                path: cur_rel.unwrap_or(cur_path),
                changes,
                read_only_blocked,
                embedded,
                error: err_msg,
            });
        }
    }

    Ok(ModifySongsResponse {
        dry_run: req.dry_run,
        matched_songs: ordered_ids.len(),
        changed_songs,
        embedded_songs,
        read_only_blocked_count,
        failed_songs,
        items,
    })
}
