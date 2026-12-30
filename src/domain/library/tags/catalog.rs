//! 标签词典管理、单曲标签与自定义 KV 字段的读写及扫描入库事务同步。

use std::collections::BTreeMap;

use sqlx::{Row, Sqlite, Transaction};

use super::types::{
    BatchAssignTagsRequest, BatchAssignTagsResponse, CreateTagRequest, CustomFieldItem,
    CustomFieldKeySummary, MergeTagsRequest, MergeTagsResponse, TagSummary, UpdateTagRequest,
    normalize_custom_field_key, normalize_tag_name,
};
use crate::core::config::settings::Settings;
use crate::core::db::connection::connect;
use crate::core::error::{MeloError, MeloResult};

/// 在现有事务中幂等确保标签存在并返回 `(tag_id, display_name)`。
///
/// # 参数
/// - `tx`：SQLite 写事务
/// - `raw_name`：标签名
/// - `now`：RFC3339 当前时间
///
/// # 返回值
/// - `MeloResult<(i64, String)>`：`(tag_id, display_name)`
pub(crate) async fn ensure_tag_in_tx(
    tx: &mut Transaction<'_, Sqlite>,
    raw_name: &str,
    now: &str,
) -> MeloResult<(i64, String)> {
    let (display, normalized) = normalize_tag_name(raw_name)?;
    if let Some((id, existing_name)) = sqlx::query_as::<_, (i64, String)>(
        "SELECT id, name FROM tags WHERE normalized_name = ? LIMIT 1",
    )
    .bind(&normalized)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?
    {
        return Ok((id, existing_name));
    }

    let id: i64 = sqlx::query_scalar(
        "INSERT INTO tags (name, normalized_name, created_at, updated_at)
         VALUES (?, ?, ?, ?)
         RETURNING id",
    )
    .bind(&display)
    .bind(&normalized)
    .bind(now)
    .bind(now)
    .fetch_one(&mut **tx)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;
    Ok((id, display))
}

/// 在扫描入库事务中将音频内嵌的 `MELO_TAG` / `MELO_TAGS` 无损并入 `song_tags`（不冲掉已有手工标签）。
pub(crate) async fn sync_embedded_tags_in_tx(
    tx: &mut Transaction<'_, Sqlite>,
    song_id: i64,
    embedded_tags: &[String],
    now: &str,
) -> MeloResult<()> {
    for raw in embedded_tags {
        let Ok((tag_id, _)) = ensure_tag_in_tx(tx, raw, now).await else {
            continue;
        };
        sqlx::query(
            "INSERT OR IGNORE INTO song_tags (song_id, tag_id, created_at) VALUES (?, ?, ?)",
        )
        .bind(song_id)
        .bind(tag_id)
        .bind(now)
        .execute(&mut **tx)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    }
    Ok(())
}

/// 在扫描入库事务中将音频内嵌的 `MELO_FIELD_<KEY>` 同步进 `song_custom_fields`（不覆盖已有 `manual` 值）。
pub(crate) async fn sync_embedded_custom_fields_in_tx(
    tx: &mut Transaction<'_, Sqlite>,
    song_id: i64,
    embedded_fields: &BTreeMap<String, String>,
    now: &str,
) -> MeloResult<()> {
    for (raw_k, raw_v) in embedded_fields {
        let Ok(key) = normalize_custom_field_key(raw_k) else {
            continue;
        };
        let val = raw_v.trim();
        if val.is_empty() {
            continue;
        }
        sqlx::query(
            "INSERT INTO song_custom_fields (song_id, field_key, field_value, source, updated_at)
             VALUES (?, ?, ?, 'embedded', ?)
             ON CONFLICT(song_id, field_key) DO UPDATE SET
               field_value = CASE WHEN song_custom_fields.source = 'manual' THEN song_custom_fields.field_value ELSE excluded.field_value END,
               updated_at = CASE WHEN song_custom_fields.source = 'manual' THEN song_custom_fields.updated_at ELSE excluded.updated_at END",
        )
        .bind(song_id)
        .bind(&key)
        .bind(val)
        .bind(now)
        .execute(&mut **tx)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    }
    Ok(())
}

/// 搜索或列出标签词典（按引用曲目数倒序 + 名称正序，方便复用高频标签）。
///
/// # 参数
/// - `settings`：全局配置
/// - `keyword`：可选搜索词（模糊匹配标签名）
///
/// # 返回值
/// - `MeloResult<Vec<TagSummary>>`：标签词典列表
pub async fn list_tags(settings: &Settings, keyword: Option<&str>) -> MeloResult<Vec<TagSummary>> {
    let pool = connect(settings).await?;
    let kw = keyword.map(str::trim).filter(|s| !s.is_empty());

    let rows = if let Some(q) = kw {
        let pattern = format!("%{}%", q.to_lowercase());
        sqlx::query(
            "SELECT t.id, t.name, t.normalized_name, t.color, t.description, t.updated_at,
                    COUNT(st.song_id) AS song_count
             FROM tags t
             LEFT JOIN song_tags st ON st.tag_id = t.id
             WHERE t.normalized_name LIKE ?
             GROUP BY t.id
             ORDER BY song_count DESC, LOWER(t.name) ASC",
        )
        .bind(pattern)
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?
    } else {
        sqlx::query(
            "SELECT t.id, t.name, t.normalized_name, t.color, t.description, t.updated_at,
                    COUNT(st.song_id) AS song_count
             FROM tags t
             LEFT JOIN song_tags st ON st.tag_id = t.id
             GROUP BY t.id
             ORDER BY song_count DESC, LOWER(t.name) ASC",
        )
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?
    };

    rows.into_iter()
        .map(|row| {
            Ok(TagSummary {
                id: row.try_get("id")?,
                name: row.try_get("name")?,
                normalized_name: row.try_get("normalized_name")?,
                color: row.try_get("color")?,
                description: row.try_get("description")?,
                song_count: row.try_get::<i64, _>("song_count")? as u64,
                updated_at: row.try_get("updated_at")?,
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(|err| MeloError::Message(err.to_string()))
}

/// 按 ID 查询单个标签摘要。
pub async fn get_tag_by_id(settings: &Settings, id: i64) -> MeloResult<Option<TagSummary>> {
    let pool = connect(settings).await?;
    let row = sqlx::query(
        "SELECT t.id, t.name, t.normalized_name, t.color, t.description, t.updated_at,
                COUNT(st.song_id) AS song_count
         FROM tags t
         LEFT JOIN song_tags st ON st.tag_id = t.id
         WHERE t.id = ?
         GROUP BY t.id",
    )
    .bind(id)
    .fetch_optional(&pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    row.map(|row| {
        Ok(TagSummary {
            id: row.try_get("id")?,
            name: row.try_get("name")?,
            normalized_name: row.try_get("normalized_name")?,
            color: row.try_get("color")?,
            description: row.try_get("description")?,
            song_count: row.try_get::<i64, _>("song_count")? as u64,
            updated_at: row.try_get("updated_at")?,
        })
    })
    .transpose()
    .map_err(|err: sqlx::Error| MeloError::Message(err.to_string()))
}

/// 创建（或幂等返回已有）标签词典条目。
pub async fn create_tag(settings: &Settings, req: &CreateTagRequest) -> MeloResult<TagSummary> {
    let (display, normalized) = normalize_tag_name(&req.name)?;
    let pool = connect(settings).await?;
    let now = crate::core::db::now_text();
    let color = req
        .color
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let description = req
        .description
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let id: i64 = sqlx::query_scalar(
        "INSERT INTO tags (name, normalized_name, color, description, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT(normalized_name) DO UPDATE SET
           color = COALESCE(excluded.color, tags.color),
           description = COALESCE(excluded.description, tags.description),
           updated_at = excluded.updated_at
         RETURNING id",
    )
    .bind(&display)
    .bind(&normalized)
    .bind(&color)
    .bind(&description)
    .bind(&now)
    .bind(&now)
    .fetch_one(&pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    get_tag_by_id(settings, id)
        .await?
        .ok_or_else(|| MeloError::Message(format!("tag_not_found:{id}")))
}

/// 更新标签展示名、颜色或备注（重命名与其他标签撞名时返回 `tag_conflict`）。
pub async fn update_tag(
    settings: &Settings,
    id: i64,
    req: &UpdateTagRequest,
) -> MeloResult<TagSummary> {
    let Some(existing) = get_tag_by_id(settings, id).await? else {
        return Err(MeloError::Message(format!("tag_not_found:{id}")));
    };
    let (next_name, next_norm) = match req.name.as_deref() {
        Some(raw) => normalize_tag_name(raw)?,
        None => (existing.name, existing.normalized_name),
    };
    let next_color = match req.color.as_deref() {
        Some(c) => {
            let trimmed = c.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        None => existing.color,
    };
    let next_desc = match req.description.as_deref() {
        Some(d) => {
            let trimmed = d.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        None => existing.description,
    };

    let pool = connect(settings).await?;
    let conflict = sqlx::query_scalar::<_, i64>(
        "SELECT id FROM tags WHERE normalized_name = ? AND id != ? LIMIT 1",
    )
    .bind(&next_norm)
    .bind(id)
    .fetch_optional(&pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;
    if conflict.is_some() {
        return Err(MeloError::Message("tag_conflict".to_string()));
    }

    let now = crate::core::db::now_text();
    sqlx::query(
        "UPDATE tags SET name = ?, normalized_name = ?, color = ?, description = ?, updated_at = ? WHERE id = ?",
    )
    .bind(&next_name)
    .bind(&next_norm)
    .bind(&next_color)
    .bind(&next_desc)
    .bind(&now)
    .bind(id)
    .execute(&pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    get_tag_by_id(settings, id)
        .await?
        .ok_or_else(|| MeloError::Message(format!("tag_not_found:{id}")))
}

/// 将源标签无损合并进目标标签（迁移全部曲目关联并删除源标签）。
pub async fn merge_tags(
    settings: &Settings,
    req: &MergeTagsRequest,
) -> MeloResult<MergeTagsResponse> {
    if req.source_tag_id == req.target_tag_id {
        return Err(MeloError::Message("cannot_merge_same_tag".to_string()));
    }
    if get_tag_by_id(settings, req.source_tag_id).await?.is_none() {
        return Err(MeloError::Message(format!(
            "tag_not_found:{}",
            req.source_tag_id
        )));
    }
    if get_tag_by_id(settings, req.target_tag_id).await?.is_none() {
        return Err(MeloError::Message(format!(
            "tag_not_found:{}",
            req.target_tag_id
        )));
    }

    let pool = connect(settings).await?;
    let now = crate::core::db::now_text();
    let mut tx = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

    let affected_songs: u64 =
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM song_tags WHERE tag_id = ?")
            .bind(req.source_tag_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))? as u64;

    sqlx::query(
        "INSERT OR IGNORE INTO song_tags (song_id, tag_id, created_at)
         SELECT song_id, ?, ? FROM song_tags WHERE tag_id = ?",
    )
    .bind(req.target_tag_id)
    .bind(&now)
    .bind(req.source_tag_id)
    .execute(&mut *tx)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    sqlx::query("DELETE FROM tags WHERE id = ?")
        .bind(req.source_tag_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

    sqlx::query("UPDATE tags SET updated_at = ? WHERE id = ?")
        .bind(&now)
        .bind(req.target_tag_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

    tx.commit()
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

    let target = get_tag_by_id(settings, req.target_tag_id)
        .await?
        .ok_or_else(|| MeloError::Message(format!("tag_not_found:{}", req.target_tag_id)))?;
    Ok(MergeTagsResponse {
        target,
        affected_songs,
    })
}

/// 删除标签词典条目及其曲目关联（不影响歌曲本体）。
pub async fn delete_tag(settings: &Settings, id: i64) -> MeloResult<()> {
    let pool = connect(settings).await?;
    let res = sqlx::query("DELETE FROM tags WHERE id = ?")
        .bind(id)
        .execute(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    if res.rows_affected() == 0 {
        return Err(MeloError::Message(format!("tag_not_found:{id}")));
    }
    Ok(())
}

/// 按名称查找标签 ID（忽略大小写）。
pub async fn find_tag_id_by_name(settings: &Settings, raw_name: &str) -> MeloResult<Option<i64>> {
    let (_, normalized) = normalize_tag_name(raw_name)?;
    let pool = connect(settings).await?;
    sqlx::query_scalar::<_, i64>("SELECT id FROM tags WHERE normalized_name = ? LIMIT 1")
        .bind(&normalized)
        .fetch_optional(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))
}

/// 读取单首曲目的全部标签摘要。
pub async fn get_song_tags(settings: &Settings, song_id: i64) -> MeloResult<Vec<TagSummary>> {
    let pool = connect(settings).await?;
    let rows = sqlx::query(
        "SELECT t.id, t.name, t.normalized_name, t.color, t.description, t.updated_at,
                (SELECT COUNT(*) FROM song_tags st2 WHERE st2.tag_id = t.id) AS song_count
         FROM song_tags st
         INNER JOIN tags t ON t.id = st.tag_id
         WHERE st.song_id = ?
         ORDER BY LOWER(t.name) ASC",
    )
    .bind(song_id)
    .fetch_all(&pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    rows.into_iter()
        .map(|row| {
            Ok(TagSummary {
                id: row.try_get("id")?,
                name: row.try_get("name")?,
                normalized_name: row.try_get("normalized_name")?,
                color: row.try_get("color")?,
                description: row.try_get("description")?,
                song_count: row.try_get::<i64, _>("song_count")? as u64,
                updated_at: row.try_get("updated_at")?,
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(|err| MeloError::Message(err.to_string()))
}

/// 整体替换单首曲目的自定义标签集合（不存在的标签自动入词典）。
pub async fn set_song_tags(
    settings: &Settings,
    song_id: i64,
    tag_names: &[String],
) -> MeloResult<Vec<TagSummary>> {
    let pool = connect(settings).await?;
    let exists = sqlx::query_scalar::<_, i64>("SELECT id FROM songs WHERE id = ? LIMIT 1")
        .bind(song_id)
        .fetch_optional(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    if exists.is_none() {
        return Err(MeloError::SongNotFound(song_id));
    }

    let now = crate::core::db::now_text();
    let mut tx = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

    sqlx::query("DELETE FROM song_tags WHERE song_id = ?")
        .bind(song_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

    for raw in tag_names {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let (tag_id, _) = ensure_tag_in_tx(&mut tx, trimmed, &now).await?;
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

    tx.commit()
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    get_song_tags(settings, song_id).await
}

/// 批量为多首曲目追加/移除标签。
pub async fn batch_assign_tags(
    settings: &Settings,
    req: &BatchAssignTagsRequest,
) -> MeloResult<BatchAssignTagsResponse> {
    if req.song_ids.is_empty() {
        return Ok(BatchAssignTagsResponse {
            song_count: 0,
            added_links: 0,
            removed_links: 0,
        });
    }
    let pool = connect(settings).await?;
    let now = crate::core::db::now_text();
    let mut tx = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

    let mut add_ids = Vec::new();
    for raw in &req.add_tags {
        if raw.trim().is_empty() {
            continue;
        }
        let (id, _) = ensure_tag_in_tx(&mut tx, raw, &now).await?;
        add_ids.push(id);
    }

    let mut remove_norms = Vec::new();
    for raw in &req.remove_tags {
        if let Ok((_, norm)) = normalize_tag_name(raw) {
            remove_norms.push(norm);
        }
    }

    let mut added_links = 0u64;
    let mut removed_links = 0u64;
    for &song_id in &req.song_ids {
        for &tag_id in &add_ids {
            let res = sqlx::query(
                "INSERT OR IGNORE INTO song_tags (song_id, tag_id, created_at) VALUES (?, ?, ?)",
            )
            .bind(song_id)
            .bind(tag_id)
            .bind(&now)
            .execute(&mut *tx)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
            added_links += res.rows_affected();
        }
        for norm in &remove_norms {
            let res = sqlx::query(
                "DELETE FROM song_tags WHERE song_id = ? AND tag_id IN (SELECT id FROM tags WHERE normalized_name = ?)",
            )
            .bind(song_id)
            .bind(norm)
            .execute(&mut *tx)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
            removed_links += res.rows_affected();
        }
    }

    tx.commit()
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

    Ok(BatchAssignTagsResponse {
        song_count: req.song_ids.len(),
        added_links,
        removed_links,
    })
}

/// 读取单首曲目的全部自定义 KV 灵活字段。
pub async fn get_song_custom_fields(
    settings: &Settings,
    song_id: i64,
) -> MeloResult<Vec<CustomFieldItem>> {
    let pool = connect(settings).await?;
    let rows = sqlx::query(
        "SELECT field_key, field_value, source, updated_at
         FROM song_custom_fields
         WHERE song_id = ?
         ORDER BY field_key ASC",
    )
    .bind(song_id)
    .fetch_all(&pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    rows.into_iter()
        .map(|row| {
            Ok(CustomFieldItem {
                key: row.try_get("field_key")?,
                value: row.try_get("field_value")?,
                source: row.try_get("source")?,
                updated_at: row.try_get("updated_at")?,
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(|err| MeloError::Message(err.to_string()))
}

/// 整体替换单首曲目的自定义 KV 字段（值为空字符串的键自动移除）。
pub async fn set_song_custom_fields(
    settings: &Settings,
    song_id: i64,
    fields: &BTreeMap<String, String>,
) -> MeloResult<Vec<CustomFieldItem>> {
    let pool = connect(settings).await?;
    let exists = sqlx::query_scalar::<_, i64>("SELECT id FROM songs WHERE id = ? LIMIT 1")
        .bind(song_id)
        .fetch_optional(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    if exists.is_none() {
        return Err(MeloError::SongNotFound(song_id));
    }

    let now = crate::core::db::now_text();
    let mut tx = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

    sqlx::query("DELETE FROM song_custom_fields WHERE song_id = ?")
        .bind(song_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

    for (raw_k, raw_v) in fields {
        let key = normalize_custom_field_key(raw_k)?;
        let val = raw_v.trim();
        if val.is_empty() {
            continue;
        }
        sqlx::query(
            "INSERT INTO song_custom_fields (song_id, field_key, field_value, source, updated_at)
             VALUES (?, ?, ?, 'manual', ?)",
        )
        .bind(song_id)
        .bind(&key)
        .bind(val)
        .bind(&now)
        .execute(&mut *tx)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    }

    tx.commit()
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    get_song_custom_fields(settings, song_id).await
}

/// 列出曲库中已发现的全部自定义字段键及高频值（供前端条件菜单动态发现与自动补全）。
pub async fn list_custom_field_keys(settings: &Settings) -> MeloResult<Vec<CustomFieldKeySummary>> {
    let pool = connect(settings).await?;
    let rows = sqlx::query(
        "SELECT field_key, field_value, COUNT(*) AS cnt
         FROM song_custom_fields
         GROUP BY field_key, field_value
         ORDER BY field_key ASC, cnt DESC, field_value ASC",
    )
    .fetch_all(&pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    let mut grouped: BTreeMap<String, (u64, Vec<String>)> = BTreeMap::new();
    for row in rows {
        let key: String = row
            .try_get("field_key")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let val: String = row
            .try_get("field_value")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let cnt = row
            .try_get::<i64, _>("cnt")
            .map_err(|err| MeloError::Message(err.to_string()))? as u64;
        let entry = grouped.entry(key).or_insert_with(|| (0, Vec::new()));
        entry.0 += cnt;
        if entry.1.len() < 12 {
            entry.1.push(val);
        }
    }

    let mut out: Vec<CustomFieldKeySummary> = grouped
        .into_iter()
        .map(|(key, (song_count, top_values))| CustomFieldKeySummary {
            key,
            song_count,
            top_values,
        })
        .collect();
    out.sort_by(|a, b| b.song_count.cmp(&a.song_count).then(a.key.cmp(&b.key)));
    Ok(out)
}
