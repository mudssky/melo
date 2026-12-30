use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use serde::{Deserialize, Serialize};
use sqlx::{Row, Sqlite, Transaction};
use utoipa::ToSchema;

use crate::core::config::settings::Settings;
use crate::core::db::connection::connect;
use crate::core::error::{MeloError, MeloResult};
use crate::domain::library::query::{
    SortOrder, TrackSortBy, build_song_order_sql, build_song_search_sql,
};
use crate::domain::library::repository::LibraryRepository;
use crate::domain::library::tag_writer::{EmbeddedTagPatch, write_embedded_tags_atomic};
use crate::domain::playlist::query::SmartQuery;

#[cfg(test)]
mod tests;

/// 规范化标签名称：去除首尾空白、统一斜杠层级并清理空段（保留原始大小写供展示）。
///
/// # 参数
/// - `raw`：原始标签名（如 `"  Vtuber / AZKi  "`）
///
/// # 返回值
/// - `MeloResult<(String, String)>`：`(display_name, normalized_name)`
pub fn normalize_tag_name(raw: &str) -> MeloResult<(String, String)> {
    let segs: Vec<String> = raw
        .trim()
        .trim_start_matches('#')
        .replace('\\', "/")
        .split('/')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    if segs.is_empty() {
        return Err(MeloError::Message("invalid_tag_name".to_string()));
    }
    let display = segs.join("/");
    let normalized = display.to_lowercase();
    Ok((display, normalized))
}

/// 规范化自定义字段键名（仅允许字母、数字、下划线与连字符，统一小写）。
///
/// # 参数
/// - `raw`：原始字段键名
///
/// # 返回值
/// - `MeloResult<String>`：规范化小写键名
pub fn normalize_custom_field_key(raw: &str) -> MeloResult<String> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty()
        || trimmed.len() > 64
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(MeloError::Message(format!(
            "invalid_custom_field_key:{raw}"
        )));
    }
    Ok(trimmed)
}

/// 标签词典摘要项（含曲目引用数，供搜索联想、层级树与标签管理页共用）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct TagSummary {
    /// 标签 ID。
    pub id: i64,
    /// 标签展示名称（支持层级路径，如 `Vtuber/AZKi`、`语言/日语`）。
    pub name: String,
    /// 归一化小写名称（用于去重与层级前缀查询）。
    pub normalized_name: String,
    /// 可选十六进制标签颜色（如 `#b57420`）。
    pub color: Option<String>,
    /// 可选说明备注。
    pub description: Option<String>,
    /// 关联曲目数。
    pub song_count: u64,
    /// 更新时间（RFC3339）。
    pub updated_at: String,
}

/// 创建标签请求。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct CreateTagRequest {
    /// 标签名（支持层级路径如 `Vtuber/AZKi`）。
    pub name: String,
    /// 可选颜色（如 `#0f8a64`）。
    #[serde(default)]
    pub color: Option<String>,
    /// 可选描述。
    #[serde(default)]
    pub description: Option<String>,
}

/// 更新/重命名标签请求。
#[derive(Debug, Clone, Default, Deserialize, Serialize, ToSchema)]
pub struct UpdateTagRequest {
    /// 新标签名（若与其他已有标签冲突返回 `tag_conflict`）。
    #[serde(default)]
    pub name: Option<String>,
    /// 更新颜色（传空字符串可清除）。
    #[serde(default)]
    pub color: Option<String>,
    /// 更新描述（传空字符串可清除）。
    #[serde(default)]
    pub description: Option<String>,
}

/// 合并同义标签请求（将 `source_tag_id` 下全部曲目无损迁入 `target_tag_id` 并删除源标签）。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct MergeTagsRequest {
    /// 被合并的源标签 ID（合并后删除）。
    pub source_tag_id: i64,
    /// 保留的目标标签 ID。
    pub target_tag_id: i64,
}

/// 合并同义标签响应。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct MergeTagsResponse {
    /// 保留的目标标签最新快照。
    pub target: TagSummary,
    /// 从源标签迁移或去重合并的曲目关联数。
    pub affected_songs: u64,
}

/// 批量给多首曲目增删标签请求。
#[derive(Debug, Clone, Default, Deserialize, Serialize, ToSchema)]
pub struct BatchAssignTagsRequest {
    /// 目标歌曲 ID 列表。
    pub song_ids: Vec<i64>,
    /// 要追加的标签名列表（不存在时自动创建入词典）。
    #[serde(default)]
    pub add_tags: Vec<String>,
    /// 要移除的标签名列表。
    #[serde(default)]
    pub remove_tags: Vec<String>,
}

/// 批量增删标签响应。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct BatchAssignTagsResponse {
    /// 处理的歌曲数。
    pub song_count: usize,
    /// 新增的关联条数。
    pub added_links: u64,
    /// 移除的关联条数。
    pub removed_links: u64,
}

/// 单首曲目的自定义 KV 字段条目。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct CustomFieldItem {
    /// 字段键名（小写，如 `vtubername`）。
    pub key: String,
    /// 字段值。
    pub value: String,
    /// 来源（`manual` / `embedded` / `beets_import`）。
    pub source: String,
    /// 最近更新时间。
    pub updated_at: String,
}

/// 曲库中已发现的自定义字段键汇总（供可视化条件构造器自动发现字段与值联想）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct CustomFieldKeySummary {
    /// 字段键名。
    pub key: String,
    /// 拥有该字段的曲目数量。
    pub song_count: u64,
    /// 高频示例值列表（按出现频次倒序，最多 12 个）。
    pub top_values: Vec<String>,
}

/// 单首曲目全字段原子嵌入音频本体结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct EmbedSongAllResult {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 写入的音频文件路径。
    pub path: String,
    /// 嵌入的自定义标签数量。
    pub embedded_tag_count: usize,
    /// 嵌入的自定义 KV 字段数量。
    pub embedded_field_count: usize,
}

/// 增强曲目摘要（附带扩展标准字段、标签列表与自定义字段，供 `melo library ls` 与智能拉歌构造器实时预览共用）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct EnrichedSongItem {
    /// 歌曲 ID。
    pub id: i64,
    /// 标题。
    pub title: String,
    /// 艺术家。
    pub artist: Option<String>,
    /// 专辑名。
    pub album: Option<String>,
    /// 发行年份（优先单曲年份，缺省回退专辑年份）。
    pub year: Option<i32>,
    /// 流派。
    pub genre: Option<String>,
    /// BPM 节拍速度。
    pub bpm: Option<u32>,
    /// 语言。
    pub language: Option<String>,
    /// 主内容分组。
    pub grouping: Option<String>,
    /// 作曲。
    pub composer: Option<String>,
    /// 作词。
    pub lyricist: Option<String>,
    /// 编曲。
    pub arranger: Option<String>,
    /// 备注。
    pub comment: Option<String>,
    /// 音频格式（如 `flac` / `mp3`）。
    pub format: Option<String>,
    /// 时长（秒）。
    pub duration_seconds: Option<f64>,
    /// 歌词来源类型。
    pub lyrics_source_kind: String,
    /// 是否红心喜欢。
    pub is_favorite: bool,
    /// 半星评分（`0..=10`）。
    pub rating: u8,
    /// 磁盘绝对路径。
    pub path: String,
    /// 相对曲库根路径。
    pub relative_path: Option<String>,
    /// 所属自定义标签名列表。
    pub tags: Vec<String>,
    /// 自定义 KV 字段映射。
    pub custom_fields: BTreeMap<String, String>,
}

/// 增强查询响应（含汇总时长、平均 BPM 与分页命中明细）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct EnrichedSongQueryResponse {
    /// 实际解析的 SmartQuery 文本。
    pub query: String,
    /// 命中曲目总数。
    pub total: usize,
    /// 命中全部曲目的预计总时长（秒）。
    pub total_duration_seconds: f64,
    /// 命中曲目中含 BPM 项的平均 BPM。
    pub average_bpm: Option<u32>,
    /// 命中全部曲目的有序 ID 列表（最多 2000 条，便于前端一键拉起整批临时队列）。
    pub matched_song_ids: Vec<i64>,
    /// 当前页增强曲目列表。
    pub items: Vec<EnrichedSongItem>,
}

/// 批量修改曲目元数据/标签/自定义字段请求（对应 `melo library modify` 与批量打标）。
#[derive(Debug, Clone, Default, Deserialize, Serialize, ToSchema)]
pub struct ModifySongsRequest {
    /// 可选 SmartQuery 筛选表达式（与 `song_ids` 至少提供其一）。
    #[serde(default)]
    pub query: Option<String>,
    /// 可选显式歌曲 ID 列表。
    #[serde(default)]
    pub song_ids: Option<Vec<i64>>,
    /// 待批量设置的标准字段映射（支持 `title`/`artist`/`album`/`genre`/`year`/`bpm`/`language`/`grouping`/`comment`/`composer`/`lyricist`/`arranger`/`compilation`/`isrc`/`musicbrainz_track_id`；传空字符串表示清空可选字段）。
    #[serde(default)]
    pub set_fields: BTreeMap<String, String>,
    /// 要追加的自定义标签名列表。
    #[serde(default)]
    pub add_tags: Vec<String>,
    /// 要移除的自定义标签名列表。
    #[serde(default)]
    pub remove_tags: Vec<String>,
    /// 要设置的自定义 KV 字段映射。
    #[serde(default)]
    pub set_custom_fields: BTreeMap<String, String>,
    /// 要删除的自定义 KV 字段键列表。
    #[serde(default)]
    pub unset_custom_fields: Vec<String>,
    /// 修改后是否同步原子嵌入音频文件本体（默认 `false` 仅快写 SQLite；`true` 受只读保护限制）。
    #[serde(default)]
    pub embed: bool,
    /// 演练预览模式（默认 `true`，仅返回变更 Diff 不修改数据库与磁盘）。
    #[serde(default = "default_true")]
    pub dry_run: bool,
    /// 返回明细条目上限（默认 200）。
    #[serde(default)]
    pub limit: Option<usize>,
}

fn default_true() -> bool {
    true
}

/// 单首曲目在批量修改中的变更预览/结果条目。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct ModifySongDiffItem {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 歌曲标题。
    pub title: String,
    /// 相对路径或绝对路径。
    pub path: String,
    /// 变更项描述列表（如 `grouping: None -> "Vtuber/AZKi"`、`+tag:语言/日语`）。
    pub changes: Vec<String>,
    /// 若请求 `embed=true` 时是否会因只读保护被阻断。
    pub read_only_blocked: bool,
    /// 实际执行后的嵌入状态（仅 `dry_run=false` 且 `embed=true` 时有值）。
    pub embedded: bool,
    /// 单曲执行错误（若有）。
    pub error: Option<String>,
}

/// 批量修改预览或执行响应。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct ModifySongsResponse {
    /// 是否为演练预览。
    pub dry_run: bool,
    /// 命中的总曲目数。
    pub matched_songs: usize,
    /// 发生实际改动的曲目数。
    pub changed_songs: usize,
    /// 若 `embed=true`，实际原子嵌入成功的曲目数。
    pub embedded_songs: usize,
    /// 因只读保护被阻断的曲目数。
    pub read_only_blocked_count: usize,
    /// 失败条数。
    pub failed_songs: usize,
    /// 明细条目（按 `limit` 截断）。
    pub items: Vec<ModifySongDiffItem>,
}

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
