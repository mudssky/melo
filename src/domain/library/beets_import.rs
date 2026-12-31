//! beets `musiclibrary.db` 一次性只读迁移导入引擎。
//!
//! 设计约束：
//! - 严格以 SQLite `read_only(true)` 模式打开源 `musiclibrary.db`，绝不写入或改动原库；
//! - 默认只写入 Melo SQLite（`song_custom_fields` 与可选静态歌单），绝不修改磁盘音频原文件；
//! - 支持三层曲目匹配：归一化相对路径后缀（兼容 Windows `D:\...` 与 Linux 挂载根）→ 唯一文件名 → 标题+艺人+时长（±3s）；
//! - 默认跳过 `lyrics_language`，并将常见 beets 长键名洗成简洁短 key（`vtubername→vtuber`、`singername→singer`、`llgroupname/groupname→group`、`data_source→source`），支持 `--map old=new` 自由定制；
//! - 默认 `--dry-run` 预览匹配率与写入统计，显式 `--apply` 才幂等落库。

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use sqlx::Row;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

use crate::core::config::settings::Settings;
use crate::core::db::connection::connect;
use crate::core::error::{MeloError, MeloResult};
use crate::domain::playlist::service::PlaylistService;

/// beets 迁移默认跳过的属性键（用户确认 `lyrics_language` 不准确，默认不迁移）。
pub const DEFAULT_EXCLUDED_BEETS_KEYS: &[&str] = &["lyrics_language"];

/// beets 迁移默认短 key 映射表。
pub fn default_beets_key_map() -> BTreeMap<String, String> {
    BTreeMap::from([
        ("vtubername".to_string(), "vtuber".to_string()),
        ("singername".to_string(), "singer".to_string()),
        ("llgroupname".to_string(), "group".to_string()),
        ("groupname".to_string(), "group".to_string()),
        ("data_source".to_string(), "source".to_string()),
        ("playlist".to_string(), "playlist".to_string()),
    ])
}

/// beets 只读迁移执行参数。
#[derive(Debug, Clone)]
pub struct BeetsImportOptions {
    /// 源 `musiclibrary.db` 路径（严格只读打开）。
    pub db_path: PathBuf,
    /// `false` 为仅预览（默认），`true` 才执行幂等落库。
    pub apply: bool,
    /// 源键名 → 目标自定义字段短 key 映射（键名均按小写匹配）。
    pub key_map: BTreeMap<String, String>,
    /// 若非空，仅迁移白名单中的源键名。
    pub include_keys: BTreeSet<String>,
    /// 跳过的源键名集合（默认含 `lyrics_language`）。
    pub exclude_keys: BTreeSet<String>,
    /// 是否将 beets `playlist` 属性同步创建/追加为 Melo 静态歌单（默认 `false`，避免与文件夹歌单重复）。
    pub create_playlists: bool,
    /// 若 Melo 中该歌曲已存在同名自定义字段，是否覆盖（默认 `false` 保留既有值）。
    pub overwrite_existing: bool,
    /// 可选显式剥离的源路径前缀（如 `D:/BaiduSyncdisk/MusicLibrary`）。
    pub strip_prefix: Option<String>,
}

impl BeetsImportOptions {
    /// 以安全默认值构造迁移选项（dry-run、跳过 `lyrics_language`、启用短 key 映射、不覆写既有字段）。
    pub fn new(db_path: PathBuf) -> Self {
        Self {
            db_path,
            apply: false,
            key_map: default_beets_key_map(),
            include_keys: BTreeSet::new(),
            exclude_keys: DEFAULT_EXCLUDED_BEETS_KEYS
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            create_playlists: false,
            overwrite_existing: false,
            strip_prefix: None,
        }
    }
}

/// beets 迁移预览 / 执行报告。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BeetsImportReport {
    /// 本次是否为预览模式（未写入数据库）。
    pub dry_run: bool,
    /// 源 `musiclibrary.db` 路径。
    pub source_db: String,
    /// beets `items` 总条目数。
    pub beets_items_total: usize,
    /// 携带待迁移属性的 beets 条目数。
    pub beets_items_with_attrs: usize,
    /// 通过归一化相对路径精确匹配的条目数。
    pub matched_by_relative_path: usize,
    /// 通过唯一文件名匹配的条目数。
    pub matched_by_filename: usize,
    /// 通过标题 + 艺人 + 时长兜底匹配的条目数。
    pub matched_by_metadata: usize,
    /// 未在 Melo 曲库中匹配到的条目数。
    pub unmatched_items: usize,
    /// 未匹配条目抽样（最多 10 条）。
    pub unmatched_samples: Vec<String>,
    /// 受影响的 Melo 歌曲总数。
    pub songs_affected: usize,
    /// 计划或实际写入的自定义字段条数。
    pub fields_written: usize,
    /// 因 Melo 已存在同键且未启用 `--overwrite` 而跳过的字段条数。
    pub fields_skipped_existing: usize,
    /// 按目标短 key 汇总的字段条数。
    pub field_counts_by_key: BTreeMap<String, usize>,
    /// 若启用 `--create-playlists`，各歌单计划/实际纳入的歌曲数。
    pub playlists_planned: BTreeMap<String, usize>,
    /// 实际创建或更新的静态歌单数（dry-run 为 0）。
    pub playlists_applied: usize,
}

#[derive(Debug)]
struct BeetsItemRow {
    id: i64,
    raw_path: String,
    title: String,
    artist: String,
    length: f64,
}

#[derive(Debug, Clone)]
struct MeloSongIndexEntry {
    id: i64,
    title_norm: String,
    artist_norm: String,
    duration_seconds: Option<f64>,
    relative_path_norm: Option<String>,
    parent_file_norm: Option<String>,
    file_name_norm: Option<String>,
}

/// 执行 beets `musiclibrary.db` 只读解析、多级匹配与可选幂等迁移。
///
/// # 参数
/// - `settings`：Melo 全局配置
/// - `options`：迁移参数（含只读源库路径、dry-run/apply 与键名映射）
///
/// # 返回值
/// - `MeloResult<BeetsImportReport>`：匹配统计与写入摘要
pub async fn import_beets_database(
    settings: &Settings,
    options: &BeetsImportOptions,
) -> MeloResult<BeetsImportReport> {
    if !options.db_path.is_file() {
        return Err(MeloError::Message(format!(
            "beets_db_not_found: {}",
            options.db_path.display()
        )));
    }

    // 1. 严格以 SQLite read_only(true) 打开源 beets 库，绝不写入原文件。
    let beets_opts = SqliteConnectOptions::new()
        .filename(&options.db_path)
        .read_only(true);
    let beets_pool = SqlitePoolOptions::new()
        .max_connections(2)
        .connect_with(beets_opts)
        .await
        .map_err(|err| MeloError::Message(format!("beets_db_open_readonly_failed: {err}")))?;

    let beets_items = load_beets_items(&beets_pool).await?;
    let beets_attrs = load_beets_attributes(&beets_pool).await?;
    beets_pool.close().await;

    // 2. 加载 Melo 曲库索引与既有自定义字段，构造高效内存匹配索引。
    let melo_pool = connect(settings).await?;
    let melo_songs = load_melo_song_index(&melo_pool).await?;
    let existing_fields = load_existing_custom_fields(&melo_pool).await?;

    let mut by_rel_path: HashMap<String, Vec<i64>> = HashMap::new();
    let mut by_parent_file: HashMap<String, Vec<i64>> = HashMap::new();
    let mut by_file_name: HashMap<String, Vec<i64>> = HashMap::new();
    let mut by_title_artist: HashMap<(String, String), Vec<&MeloSongIndexEntry>> = HashMap::new();

    for entry in &melo_songs {
        if let Some(rel) = &entry.relative_path_norm {
            by_rel_path.entry(rel.clone()).or_default().push(entry.id);
        }
        if let Some(pf) = &entry.parent_file_norm {
            by_parent_file.entry(pf.clone()).or_default().push(entry.id);
        }
        if let Some(fname) = &entry.file_name_norm {
            by_file_name
                .entry(fname.clone())
                .or_default()
                .push(entry.id);
        }
        if !entry.title_norm.is_empty() {
            by_title_artist
                .entry((entry.title_norm.clone(), entry.artist_norm.clone()))
                .or_default()
                .push(entry);
        }
    }

    let strip_prefix_norm = options
        .strip_prefix
        .as_deref()
        .map(normalize_slashes)
        .filter(|s| !s.is_empty());

    let mut matched_by_relative_path = 0usize;
    let mut matched_by_filename = 0usize;
    let mut matched_by_metadata = 0usize;
    let mut unmatched_items = 0usize;
    let mut unmatched_samples = Vec::new();
    let mut beets_items_with_attrs = 0usize;

    // song_id -> (target_key -> value)
    let mut planned_fields: BTreeMap<i64, BTreeMap<String, String>> = BTreeMap::new();
    // playlist_name -> BTreeSet<song_id>
    let mut planned_playlists: BTreeMap<String, BTreeSet<i64>> = BTreeMap::new();

    for item in &beets_items {
        let Some(raw_attrs) = beets_attrs.get(&item.id) else {
            continue;
        };

        let mut selected_custom: BTreeMap<String, String> = BTreeMap::new();
        let mut item_playlist_val: Option<String> = None;

        for (raw_key, raw_val) in raw_attrs {
            let src_key = raw_key.trim().to_ascii_lowercase();
            let val = raw_val.trim();
            if src_key.is_empty() || val.is_empty() {
                continue;
            }
            if src_key == "playlist" && options.create_playlists {
                item_playlist_val = Some(val.to_string());
            }
            if options.exclude_keys.contains(&src_key) {
                continue;
            }
            if !options.include_keys.is_empty() && !options.include_keys.contains(&src_key) {
                continue;
            }
            let target_key = options
                .key_map
                .get(&src_key)
                .cloned()
                .unwrap_or(src_key)
                .trim()
                .to_ascii_lowercase();
            if !target_key.is_empty() {
                selected_custom.insert(target_key, val.to_string());
            }
        }

        if selected_custom.is_empty() && item_playlist_val.is_none() {
            continue;
        }
        beets_items_with_attrs += 1;

        let matched = match_beets_item(
            item,
            strip_prefix_norm.as_deref(),
            &by_rel_path,
            &by_parent_file,
            &by_file_name,
            &by_title_artist,
        );

        let song_id = match matched {
            Some((id, MatchKind::RelativePath)) => {
                matched_by_relative_path += 1;
                id
            }
            Some((id, MatchKind::FileName)) => {
                matched_by_filename += 1;
                id
            }
            Some((id, MatchKind::Metadata)) => {
                matched_by_metadata += 1;
                id
            }
            None => {
                unmatched_items += 1;
                if unmatched_samples.len() < 10 {
                    unmatched_samples.push(format!(
                        "{} — {} ({})",
                        item.title, item.artist, item.raw_path
                    ));
                }
                continue;
            }
        };

        if !selected_custom.is_empty() {
            planned_fields
                .entry(song_id)
                .or_default()
                .extend(selected_custom);
        }
        if let Some(pl_name) = item_playlist_val {
            planned_playlists
                .entry(pl_name)
                .or_default()
                .insert(song_id);
        }
    }

    // 3. 计算最终待写字段（扣除已存在且不覆盖的字段）。
    let mut writes: Vec<(i64, String, String)> = Vec::new();
    let mut fields_skipped_existing = 0usize;
    let mut field_counts_by_key: BTreeMap<String, usize> = BTreeMap::new();
    let mut songs_with_writes: BTreeSet<i64> = BTreeSet::new();

    for (song_id, fields) in &planned_fields {
        for (key, value) in fields {
            let already = existing_fields.get(&(*song_id, key.clone()));
            if let Some(prev) = already
                && (prev == value || !options.overwrite_existing)
            {
                fields_skipped_existing += 1;
                continue;
            }
            writes.push((*song_id, key.clone(), value.clone()));
            *field_counts_by_key.entry(key.clone()).or_insert(0) += 1;
            songs_with_writes.insert(*song_id);
        }
    }

    let playlists_planned: BTreeMap<String, usize> = planned_playlists
        .iter()
        .map(|(k, v)| (k.clone(), v.len()))
        .collect();

    let mut playlists_applied = 0usize;

    // 4. 仅在 apply = true 时以单事务原子幂等落盘 Melo SQLite。
    if options.apply {
        if !writes.is_empty() {
            let now = crate::core::db::now_text();
            let mut tx = melo_pool
                .begin_with("BEGIN IMMEDIATE")
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
            for (song_id, key, value) in &writes {
                if options.overwrite_existing {
                    sqlx::query(
                        "INSERT INTO song_custom_fields (song_id, field_key, field_value, updated_at)
                         VALUES (?, ?, ?, ?)
                         ON CONFLICT(song_id, field_key) DO UPDATE SET
                           field_value = excluded.field_value,
                           updated_at = excluded.updated_at",
                    )
                    .bind(*song_id)
                    .bind(key)
                    .bind(value)
                    .bind(&now)
                    .execute(&mut *tx)
                    .await
                    .map_err(|err| MeloError::Message(err.to_string()))?;
                } else {
                    sqlx::query(
                        "INSERT INTO song_custom_fields (song_id, field_key, field_value, updated_at)
                         VALUES (?, ?, ?, ?)
                         ON CONFLICT(song_id, field_key) DO NOTHING",
                    )
                    .bind(*song_id)
                    .bind(key)
                    .bind(value)
                    .bind(&now)
                    .execute(&mut *tx)
                    .await
                    .map_err(|err| MeloError::Message(err.to_string()))?;
                }
            }
            tx.commit()
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
        }

        if options.create_playlists && !planned_playlists.is_empty() {
            let playlist_service = PlaylistService::new(settings.clone());
            for (name, song_ids_set) in &planned_playlists {
                if song_ids_set.is_empty() {
                    continue;
                }
                let ids: Vec<i64> = song_ids_set.iter().copied().collect();
                let exists = playlist_service.resolve_kind(name).await?.is_some();
                if !exists {
                    playlist_service
                        .create_static(name, Some("从 beets musiclibrary.db 导入"))
                        .await?;
                }
                playlist_service.add_songs(name, &ids).await?;
                playlists_applied += 1;
            }
        }
    }

    Ok(BeetsImportReport {
        dry_run: !options.apply,
        source_db: options.db_path.display().to_string(),
        beets_items_total: beets_items.len(),
        beets_items_with_attrs,
        matched_by_relative_path,
        matched_by_filename,
        matched_by_metadata,
        unmatched_items,
        unmatched_samples,
        songs_affected: songs_with_writes.len(),
        fields_written: writes.len(),
        fields_skipped_existing,
        field_counts_by_key,
        playlists_planned,
        playlists_applied,
    })
}

#[derive(Debug, Clone, Copy)]
enum MatchKind {
    RelativePath,
    FileName,
    Metadata,
}

fn match_beets_item(
    item: &BeetsItemRow,
    strip_prefix_norm: Option<&str>,
    by_rel_path: &HashMap<String, Vec<i64>>,
    by_parent_file: &HashMap<String, Vec<i64>>,
    by_file_name: &HashMap<String, Vec<i64>>,
    by_title_artist: &HashMap<(String, String), Vec<&MeloSongIndexEntry>>,
) -> Option<(i64, MatchKind)> {
    let norm = normalize_slashes(&item.raw_path).to_lowercase();
    let trimmed = if let Some(prefix) = strip_prefix_norm {
        let lp = prefix.to_lowercase();
        norm.strip_prefix(&lp)
            .map(|s| s.trim_start_matches('/').to_string())
            .unwrap_or_else(|| norm.clone())
    } else {
        norm.clone()
    };

    // Tier 1: 从最长到最短路径后缀匹配 Melo `relative_path`（天然兼容不同根盘符/挂载点）
    for candidate in path_suffixes(&trimmed) {
        if let Some(ids) = by_rel_path.get(&candidate)
            && ids.len() == 1
        {
            return Some((ids[0], MatchKind::RelativePath));
        }
    }
    if let Some(pf) = last_two_segments(&trimmed)
        && let Some(ids) = by_parent_file.get(&pf)
        && ids.len() == 1
    {
        return Some((ids[0], MatchKind::RelativePath));
    }

    // Tier 2: 唯一文件名匹配
    if let Some(fname) = last_segment(&trimmed)
        && let Some(ids) = by_file_name.get(&fname)
        && ids.len() == 1
    {
        return Some((ids[0], MatchKind::FileName));
    }

    // Tier 3: 标题 + 艺人 + 时长（±3s）兜底匹配
    let t_norm = normalize_text(&item.title);
    let a_norm = normalize_text(&item.artist);
    if !t_norm.is_empty()
        && let Some(candidates) = by_title_artist.get(&(t_norm, a_norm))
    {
        let mut dur_hits: Vec<i64> = candidates
            .iter()
            .filter(|c| match c.duration_seconds {
                Some(d) if d > 0.0 && item.length > 0.0 => (d - item.length).abs() <= 3.0,
                _ => candidates.len() == 1,
            })
            .map(|c| c.id)
            .collect();
        dur_hits.sort_unstable();
        dur_hits.dedup();
        if dur_hits.len() == 1 {
            return Some((dur_hits[0], MatchKind::Metadata));
        }
    }

    None
}

fn normalize_slashes(raw: &str) -> String {
    raw.trim()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_string()
}

fn path_suffixes(norm_path: &str) -> Vec<String> {
    let segs: Vec<&str> = norm_path.split('/').filter(|s| !s.is_empty()).collect();
    if segs.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    // 从包含倒数最多 4 层目录开始枚举到倒数 2 层（避免仅单文件名误撞）
    let max_depth = segs.len().min(5);
    for depth in (2..=max_depth).rev() {
        let start = segs.len() - depth;
        out.push(segs[start..].join("/"));
    }
    out
}

fn last_two_segments(norm_path: &str) -> Option<String> {
    let segs: Vec<&str> = norm_path.split('/').filter(|s| !s.is_empty()).collect();
    if segs.len() >= 2 {
        Some(format!("{}/{}", segs[segs.len() - 2], segs[segs.len() - 1]))
    } else {
        None
    }
}

fn last_segment(norm_path: &str) -> Option<String> {
    norm_path
        .rsplit('/')
        .find(|s| !s.is_empty())
        .map(str::to_string)
}

fn normalize_text(raw: &str) -> String {
    raw.trim()
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

async fn load_beets_items(pool: &sqlx::SqlitePool) -> MeloResult<Vec<BeetsItemRow>> {
    // beets `items.path` 在不同平台上可能是 BLOB 或 TEXT，CAST 为 BLOB 再按 UTF-8 解码最稳妥。
    let rows = sqlx::query(
        "SELECT id, CAST(path AS BLOB) AS path_blob,
                COALESCE(title, '') AS title,
                COALESCE(artist, '') AS artist,
                COALESCE(length, 0.0) AS length
         FROM items",
    )
    .fetch_all(pool)
    .await
    .map_err(|err| MeloError::Message(format!("beets_read_items_failed: {err}")))?;

    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let path_bytes: Vec<u8> = row
            .try_get("path_blob")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let raw_path = String::from_utf8_lossy(&path_bytes).into_owned();
        out.push(BeetsItemRow {
            id: row
                .try_get("id")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            raw_path,
            title: row
                .try_get("title")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            artist: row
                .try_get("artist")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            length: row
                .try_get("length")
                .map_err(|err| MeloError::Message(err.to_string()))?,
        });
    }
    Ok(out)
}

async fn load_beets_attributes(
    pool: &sqlx::SqlitePool,
) -> MeloResult<HashMap<i64, Vec<(String, String)>>> {
    let rows = sqlx::query(
        "SELECT entity_id, key, CAST(value AS TEXT) AS value_text
         FROM item_attributes
         WHERE value IS NOT NULL",
    )
    .fetch_all(pool)
    .await
    .map_err(|err| MeloError::Message(format!("beets_read_attributes_failed: {err}")))?;

    let mut map: HashMap<i64, Vec<(String, String)>> = HashMap::new();
    for row in rows {
        let entity_id: i64 = row
            .try_get("entity_id")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let key: String = row
            .try_get("key")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let value: String = row
            .try_get("value_text")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        map.entry(entity_id).or_default().push((key, value));
    }
    Ok(map)
}

async fn load_melo_song_index(pool: &sqlx::SqlitePool) -> MeloResult<Vec<MeloSongIndexEntry>> {
    let rows = sqlx::query(
        "SELECT s.id, s.path, s.relative_path, s.title, COALESCE(a.name, '') AS artist, s.duration_seconds
         FROM songs s
         LEFT JOIN artists a ON a.id = s.artist_id",
    )
    .fetch_all(pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let id: i64 = row
            .try_get("id")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let path: String = row
            .try_get("path")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let rel: Option<String> = row
            .try_get("relative_path")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let title: String = row
            .try_get("title")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let artist: String = row
            .try_get("artist")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let duration_seconds: Option<f64> = row
            .try_get("duration_seconds")
            .map_err(|err| MeloError::Message(err.to_string()))?;

        let norm_full = normalize_slashes(&path).to_lowercase();
        let relative_path_norm = rel
            .as_deref()
            .map(normalize_slashes)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_lowercase());
        let parent_file_norm = last_two_segments(&norm_full);
        let file_name_norm = last_segment(&norm_full);

        out.push(MeloSongIndexEntry {
            id,
            title_norm: normalize_text(&title),
            artist_norm: normalize_text(&artist),
            duration_seconds,
            relative_path_norm,
            parent_file_norm,
            file_name_norm,
        });
    }
    Ok(out)
}

async fn load_existing_custom_fields(
    pool: &sqlx::SqlitePool,
) -> MeloResult<HashMap<(i64, String), String>> {
    let rows = sqlx::query("SELECT song_id, field_key, field_value FROM song_custom_fields")
        .fetch_all(pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    let mut map = HashMap::with_capacity(rows.len());
    for row in rows {
        let song_id: i64 = row
            .try_get("song_id")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let key: String = row
            .try_get("field_key")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let val: String = row
            .try_get("field_value")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        map.insert((song_id, key), val);
    }
    Ok(map)
}

/// 格式化人类可读的 beets 迁移预览/执行报告。
pub fn format_beets_report(report: &BeetsImportReport) -> String {
    let mode = if report.dry_run {
        "DRY-RUN 预览（未写入数据库）"
    } else {
        "APPLY 已落库（仅写 Melo SQLite，未改音频原文件）"
    };
    let matched_total =
        report.matched_by_relative_path + report.matched_by_filename + report.matched_by_metadata;
    let match_rate = if report.beets_items_with_attrs > 0 {
        (matched_total as f64 / report.beets_items_with_attrs as f64) * 100.0
    } else {
        0.0
    };
    let mut lines = vec![
        format!("Beets 迁移报告 [{mode}]"),
        format!("  源库路径: {}", report.source_db),
        format!(
            "  条目统计: 总计 {} 首，含目标属性 {} 首",
            report.beets_items_total, report.beets_items_with_attrs
        ),
        format!(
            "  匹配结果: {matched_total}/{} ({match_rate:.1}%) [路径={} 文件名={} 元数据={} 未匹配={}]",
            report.beets_items_with_attrs,
            report.matched_by_relative_path,
            report.matched_by_filename,
            report.matched_by_metadata,
            report.unmatched_items
        ),
        format!(
            "  自定义字段: 影响 {} 首歌，{} {} 条（跳过既有 {} 条）",
            report.songs_affected,
            if report.dry_run {
                "待写入"
            } else {
                "已写入"
            },
            report.fields_written,
            report.fields_skipped_existing
        ),
    ];
    if !report.field_counts_by_key.is_empty() {
        let breakdown: Vec<String> = report
            .field_counts_by_key
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        lines.push(format!("  字段分布: {}", breakdown.join(", ")));
    }
    if !report.playlists_planned.is_empty() {
        lines.push(format!(
            "  静态歌单: {} {} 个（共 {} 个分类）",
            if report.dry_run {
                "计划"
            } else {
                "已更新"
            },
            if report.dry_run {
                report.playlists_planned.len()
            } else {
                report.playlists_applied
            },
            report.playlists_planned.len()
        ));
    }
    if !report.unmatched_samples.is_empty() {
        lines.push("  未匹配抽样:".to_string());
        for sample in &report.unmatched_samples {
            lines.push(format!("    - {sample}"));
        }
    }
    lines.join("\n")
}

/// 解析 CLI `--map SRC=DST` 参数列表。
pub fn parse_key_mapping(raw: &str) -> MeloResult<(String, String)> {
    let Some((src, dst)) = raw.split_once('=') else {
        return Err(MeloError::Message(format!(
            "invalid_beets_key_map: `{raw}` (expected SRC=DST)"
        )));
    };
    let src = src.trim().to_ascii_lowercase();
    let dst = dst.trim().to_ascii_lowercase();
    if src.is_empty() || dst.is_empty() {
        return Err(MeloError::Message(format!(
            "invalid_beets_key_map: `{raw}` (empty key)"
        )));
    }
    Ok((src, dst))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::app::AppState;
    use crate::domain::library::scanner::ScanOptions;

    #[tokio::test]
    async fn beets_readonly_import_matches_windows_paths_maps_short_keys_and_is_idempotent() {
        let tmp = tempfile::tempdir().unwrap();
        let lib_dir = tmp.path().join("MusicLibrary");
        let vtb_dir = lib_dir.join("Vtuber");
        let jp_dir = lib_dir.join("JapaneseSongs");
        std::fs::create_dir_all(&vtb_dir).unwrap();
        std::fs::create_dir_all(&jp_dir).unwrap();
        std::fs::write(vtb_dir.join("KanoSong.flac"), b"fake-vtb").unwrap();
        std::fs::write(jp_dir.join("AimerSong.mp3"), b"fake-jp").unwrap();

        let settings = Settings::for_test(tmp.path().join("melo.db"));
        let state = AppState::for_test_with_settings(settings.clone()).await;
        state
            .library
            .repository()
            .upsert_library_root(&lib_dir.to_string_lossy(), Some("主库"), false, true, false)
            .await
            .unwrap();
        state
            .scan_manager
            .run_scan_and_wait(
                state.library.clone(),
                None,
                vec![lib_dir.clone()],
                ScanOptions::default(),
            )
            .await
            .unwrap();

        // 构造临时只读 beets musiclibrary.db（模拟 Windows D:\BaiduSyncdisk\MusicLibrary\... 路径）
        let beets_db = tmp.path().join("musiclibrary.db");
        let b_opts = SqliteConnectOptions::new()
            .filename(&beets_db)
            .create_if_missing(true);
        let b_pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(b_opts)
            .await
            .unwrap();
        sqlx::query(
            "CREATE TABLE items (id INTEGER PRIMARY KEY, path BLOB, title TEXT, artist TEXT, length REAL)",
        )
        .execute(&b_pool)
        .await
        .unwrap();
        sqlx::query(
            "CREATE TABLE item_attributes (id INTEGER PRIMARY KEY, entity_id INTEGER, key TEXT, value TEXT)",
        )
        .execute(&b_pool)
        .await
        .unwrap();

        sqlx::query("INSERT INTO items (id, path, title, artist, length) VALUES (?, ?, ?, ?, ?)")
            .bind(1_i64)
            .bind(r"D:\BaiduSyncdisk\MusicLibrary\Vtuber\KanoSong.flac".as_bytes())
            .bind("KanoSong")
            .bind("Fixture Artist")
            .bind(180.0_f64)
            .execute(&b_pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO items (id, path, title, artist, length) VALUES (?, ?, ?, ?, ?)")
            .bind(2_i64)
            .bind(r"D:\BaiduSyncdisk\MusicLibrary\JapaneseSongs\AimerSong.mp3")
            .bind("AimerSong")
            .bind("Fixture Artist")
            .bind(180.0_f64)
            .execute(&b_pool)
            .await
            .unwrap();

        for (eid, k, v) in [
            (1_i64, "vtubername", "鹿乃"),
            (1_i64, "llgroupname", "muse"),
            (1_i64, "lyrics_language", "JA"),
            (1_i64, "playlist", "Vtuber"),
            (2_i64, "data_source", "MusicBrainz"),
            (2_i64, "lyrics_language", "JA"),
        ] {
            sqlx::query("INSERT INTO item_attributes (entity_id, key, value) VALUES (?, ?, ?)")
                .bind(eid)
                .bind(k)
                .bind(v)
                .execute(&b_pool)
                .await
                .unwrap();
        }
        b_pool.close().await;

        // 1. Dry-run 预览：跳过 lyrics_language，短 key 映射生效，不写入数据库
        let mut opts = BeetsImportOptions::new(beets_db.clone());
        opts.create_playlists = true;
        let dry = import_beets_database(&settings, &opts).await.unwrap();
        assert!(dry.dry_run);
        assert_eq!(dry.matched_by_relative_path, 2);
        assert_eq!(dry.unmatched_items, 0);
        assert_eq!(dry.fields_written, 4); // vtuber, group, playlist, source (lyrics_language skipped)
        assert_eq!(dry.field_counts_by_key.get("vtuber"), Some(&1));
        assert_eq!(dry.field_counts_by_key.get("group"), Some(&1));
        assert_eq!(dry.field_counts_by_key.get("source"), Some(&1));
        assert!(!dry.field_counts_by_key.contains_key("lyrics_language"));
        assert_eq!(dry.playlists_applied, 0);

        // 2. Apply 正式落库
        opts.apply = true;
        let applied = import_beets_database(&settings, &opts).await.unwrap();
        assert!(!applied.dry_run);
        assert_eq!(applied.fields_written, 4);
        assert_eq!(applied.playlists_applied, 1);

        // 3. 再次 Apply 必须完全幂等（全部跳过）
        let again = import_beets_database(&settings, &opts).await.unwrap();
        assert_eq!(again.fields_written, 0);
        assert_eq!(again.fields_skipped_existing, 4);
    }
}
