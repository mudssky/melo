use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};
use sqlx::{Row, SqlitePool};
use utoipa::ToSchema;

use crate::core::error::{MeloError, MeloResult};
use crate::core::model::player::QueueItem;
use crate::domain::library::repository::{LibraryRepository, SongRecord};

#[cfg(test)]
mod tests;

/// 绑定到文件夹动态歌单的规则定义（持久化于 `playlists.source_key` JSON）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct FolderPlaylistSpec {
    /// 归属曲库根目录 ID。
    pub root_id: i64,
    /// 相对于根目录的 POSIX `/` 目录路径（空字符串表示整个根目录）。
    pub relative_dir: String,
    /// 是否递归包含子目录（默认 `true`，可在单歌单上切换为仅当前层）。
    #[serde(default = "default_true")]
    pub recursive: bool,
}

fn default_true() -> bool {
    true
}

/// 规范化相对目录路径（将 `\` 转为 `/`，去除首尾斜杠，拒绝 `..` 路径穿越）。
///
/// # 参数
/// - `raw`：原始相对目录路径
///
/// # 返回值
/// - `MeloResult<String>`：规范化后的 POSIX 相对目录（根目录为空字符串 `""`）
pub fn normalize_relative_dir(raw: &str) -> MeloResult<String> {
    let replaced = raw.trim().replace('\\', "/");
    let mut parts = Vec::new();
    for seg in replaced.split('/') {
        let s = seg.trim();
        if s.is_empty() || s == "." {
            continue;
        }
        if s == ".." {
            return Err(MeloError::Message("invalid_folder_path".to_string()));
        }
        parts.push(s);
    }
    Ok(parts.join("/"))
}

/// 判断一首歌的 `relative_path` 是否落入目标目录 `relative_dir`（区分递归与仅当前层）。
///
/// # 参数
/// - `song_rel_path`：歌曲相对路径（如 `Singer/洛天依/赤伶.flac`）
/// - `target_dir`：规范化后的目标目录（`""` 表示根）
/// - `recursive`：`true` 递归包含全部子目录；`false` 仅匹配直接位于该目录下的音频
///
/// # 返回值
/// - `bool`：是否命中
pub fn matches_folder_dir(song_rel_path: &str, target_dir: &str, recursive: bool) -> bool {
    let rel = song_rel_path.trim_start_matches('/');
    if rel.is_empty() {
        return false;
    }
    let remainder = if target_dir.is_empty() {
        rel
    } else {
        let Some(rest) = rel.strip_prefix(target_dir) else {
            return false;
        };
        let Some(after_slash) = rest.strip_prefix('/') else {
            return false;
        };
        after_slash
    };
    if remainder.is_empty() {
        return false;
    }
    if recursive {
        true
    } else {
        !remainder.contains('/')
    }
}

/// 文件夹浏览器里的根目录切换摘要。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct LibraryFolderRootSummary {
    /// 根目录 ID。
    pub id: i64,
    /// 展示名（若未设置则取目录尾名）。
    pub name: String,
    /// 磁盘路径。
    pub path: String,
    /// 已索引歌曲总数。
    pub song_count: u64,
}

/// 当前文件夹下的直接子目录卡片摘要。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct LibraryFolderItem {
    /// 子目录名（如 `VocaloidCN`）。
    pub name: String,
    /// 相对根目录的完整路径（如 `Singer/洛天依`）。
    pub relative_dir: String,
    /// 该子目录（含嵌套子目录）下的全部歌曲数。
    pub song_count: usize,
    /// 直接位于该子目录下的歌曲数（不含更深层级）。
    pub direct_song_count: usize,
    /// 若该目录已固定为文件夹动态歌单，返回其歌单名。
    pub pinned_playlist_name: Option<String>,
    /// 该子目录（含嵌套子目录）累计总时长（秒）。
    #[serde(default)]
    pub total_duration_seconds: f64,
    /// 目录下曲目最近入库时间（RFC3339，供「最近更新」排序使用）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// 代表封面曲目 ID 列表（最多 4 个，按封面哈希/专辑去重）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cover_song_ids: Vec<i64>,
}

/// 文件夹浏览曲目摘要（附带 `relative_path`）。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct FolderSongSummary {
    /// 歌曲 ID。
    pub id: i64,
    /// 标题。
    pub title: String,
    /// 艺人名。
    pub artist: Option<String>,
    /// 专辑名。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    /// 时长（秒）。
    pub duration_seconds: Option<f64>,
    /// 歌词来源类型。
    pub lyrics_source_kind: String,
    /// 是否红心喜欢。
    pub is_favorite: bool,
    /// 半星评分（`0..=10`）。
    pub rating: u8,
    /// 加入时间（RFC3339）。
    #[serde(default)]
    pub added_at: String,
    /// 磁盘文件最后修改时间（Unix 秒时间戳）。
    #[serde(default)]
    pub file_mtime: i64,
    /// 相对根目录路径。
    pub relative_path: String,
}

/// `GET /api/library/folders` 响应载荷。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct LibraryFolderBrowseResponse {
    /// 已注册的全部曲库根目录。
    pub roots: Vec<LibraryFolderRootSummary>,
    /// 当前浏览的根目录 ID。
    pub current_root_id: Option<i64>,
    /// 当前根目录展示名。
    pub current_root_name: String,
    /// 当前浏览的相对目录（空字符串表示根目录顶层）。
    pub current_dir: String,
    /// 上级相对目录（根目录顶层时为 `None`）。
    pub parent_dir: Option<String>,
    /// 当前曲目列表是否递归包含子目录。
    pub recursive: bool,
    /// 当前目录若已固定为文件夹动态歌单，返回其歌单名。
    pub current_pinned_playlist_name: Option<String>,
    /// 当前目录下的直接子目录列表。
    pub subfolders: Vec<LibraryFolderItem>,
    /// 当前目录（按 `recursive` 规则）下的歌曲列表。
    pub songs: Vec<FolderSongSummary>,
}

fn db_error(err: sqlx::Error) -> MeloError {
    MeloError::Message(err.to_string())
}

/// 根目录下单首歌曲的轻量聚合行（附带绝对路径与封面去重键，避免 N+1 查询）。
struct RootSongEntry {
    summary: FolderSongSummary,
    abs_path: String,
    cover_dedup_key: Option<String>,
}

/// 文件夹歌单批量统计聚合结果。
#[derive(Debug, Clone, Default)]
pub struct FolderAggregateStats {
    /// 匹配曲目总数。
    pub count: usize,
    /// 累计总时长（秒）。
    pub total_duration_seconds: f64,
    /// 匹配曲目中最新的 `added_at`。
    pub latest_added_at: Option<String>,
    /// 代表封面曲目 ID（最多 4 个，按封面哈希/专辑去重）。
    pub cover_song_ids: Vec<i64>,
}

/// 查询某个根目录下的全部歌曲及其规范化 `relative_path` 与封面去重键。
async fn fetch_root_songs(
    pool: &SqlitePool,
    root_id: i64,
    root_path: &str,
) -> MeloResult<Vec<RootSongEntry>> {
    let root_obj = Path::new(root_path);
    let rows = sqlx::query(
        "SELECT s.id, s.path, s.relative_path, s.title, a.name AS artist, al.title AS album,
                s.duration_seconds, s.lyrics_source_kind, s.is_favorite, s.rating,
                s.added_at, s.file_mtime, s.album_id,
                ar.id AS artwork_id, ar.hash AS artwork_hash
         FROM songs s
         LEFT JOIN artists a ON a.id = s.artist_id
         LEFT JOIN albums al ON al.id = s.album_id
         LEFT JOIN artwork_refs ar ON ar.owner_kind = 'song' AND ar.owner_id = s.id
         WHERE s.root_id = ?
         ORDER BY COALESCE(s.relative_path, s.path) ASC, s.id ASC",
    )
    .bind(root_id)
    .fetch_all(pool)
    .await
    .map_err(db_error)?;

    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let abs_path: String = row.try_get("path").map_err(db_error)?;
        let stored_rel: Option<String> = row.try_get("relative_path").map_err(db_error)?;
        let rel = match stored_rel.filter(|s| !s.is_empty()) {
            Some(r) => r,
            None => {
                match LibraryRepository::compute_relative_path(root_obj, Path::new(&abs_path)) {
                    Some(derived) => derived,
                    None => continue,
                }
            }
        };
        let song_id: i64 = row.try_get("id").map_err(db_error)?;
        let artwork_id: Option<i64> = row.try_get("artwork_id").map_err(db_error)?;
        let artwork_hash: Option<String> = row.try_get("artwork_hash").map_err(db_error)?;
        let album_id: Option<i64> = row.try_get("album_id").map_err(db_error)?;
        let cover_dedup_key = artwork_id.map(|_| {
            artwork_hash
                .filter(|h| !h.trim().is_empty())
                .unwrap_or_else(|| match album_id {
                    Some(aid) => format!("album:{aid}"),
                    None => format!("song:{song_id}"),
                })
        });
        let summary = FolderSongSummary {
            id: song_id,
            title: row.try_get("title").map_err(db_error)?,
            artist: row.try_get("artist").map_err(db_error)?,
            album: row.try_get("album").map_err(db_error)?,
            duration_seconds: row.try_get("duration_seconds").map_err(db_error)?,
            lyrics_source_kind: row.try_get("lyrics_source_kind").map_err(db_error)?,
            is_favorite: row.try_get::<i64, _>("is_favorite").map_err(db_error)? != 0,
            rating: u8::try_from(row.try_get::<i64, _>("rating").map_err(db_error)?).unwrap_or(0),
            added_at: row.try_get("added_at").map_err(db_error)?,
            file_mtime: row.try_get("file_mtime").map_err(db_error)?,
            relative_path: rel,
        };
        out.push(RootSongEntry {
            summary,
            abs_path,
            cover_dedup_key,
        });
    }
    Ok(out)
}

/// 浏览指定曲库根目录与相对路径下的子文件夹及歌曲列表（零磁盘 I/O，纯 SQLite 索引聚合）。
///
/// # 参数
/// - `pool`：SQLite 连接池
/// - `library_repo`：曲库仓储
/// - `requested_root_id`：可选根目录 ID（缺省默认第一个已注册根目录）
/// - `raw_dir`：可选相对目录路径
/// - `recursive`：是否递归包含子目录曲目
/// - `pinned_map`：`(root_id, relative_dir) -> playlist_name` 已固定文件夹歌单映射
///
/// # 返回值
/// - `MeloResult<LibraryFolderBrowseResponse>`：文件夹视图快照
pub async fn browse_library_folders(
    pool: &SqlitePool,
    library_repo: &LibraryRepository,
    requested_root_id: Option<i64>,
    raw_dir: Option<&str>,
    recursive: bool,
    pinned_map: &HashMap<(i64, String), String>,
) -> MeloResult<LibraryFolderBrowseResponse> {
    let roots = library_repo.list_library_roots().await?;
    let root_summaries: Vec<LibraryFolderRootSummary> = roots
        .iter()
        .map(|r| {
            let display_name = r
                .name
                .clone()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    Path::new(&r.path)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .map(str::to_string)
                })
                .unwrap_or_else(|| r.path.clone());
            LibraryFolderRootSummary {
                id: r.id,
                name: display_name,
                path: r.path.clone(),
                song_count: r.song_count,
            }
        })
        .collect();

    let current_dir = normalize_relative_dir(raw_dir.unwrap_or(""))?;
    let parent_dir = if current_dir.is_empty() {
        None
    } else {
        match current_dir.rsplit_once('/') {
            Some((parent, _)) => Some(parent.to_string()),
            None => Some(String::new()),
        }
    };

    let selected = match requested_root_id {
        Some(id) => roots.iter().find(|r| r.id == id),
        None => roots.first(),
    };
    let Some(root) = selected else {
        return Ok(LibraryFolderBrowseResponse {
            roots: root_summaries,
            current_root_id: None,
            current_root_name: String::new(),
            current_dir,
            parent_dir,
            recursive,
            current_pinned_playlist_name: None,
            subfolders: Vec::new(),
            songs: Vec::new(),
        });
    };

    let current_root_name = root_summaries
        .iter()
        .find(|r| r.id == root.id)
        .map(|r| r.name.clone())
        .unwrap_or_else(|| root.path.clone());

    struct ChildFolderAcc {
        song_count: usize,
        direct_song_count: usize,
        total_duration_seconds: f64,
        latest_added_at: Option<String>,
        cover_song_ids: Vec<i64>,
        seen_cover_keys: HashSet<String>,
    }

    let root_songs = fetch_root_songs(pool, root.id, &root.path).await?;
    let mut folder_acc: BTreeMap<String, ChildFolderAcc> = BTreeMap::new();
    let mut matched_songs = Vec::new();

    for entry in root_songs {
        let song = entry.summary;
        let remainder = if current_dir.is_empty() {
            song.relative_path.as_str()
        } else {
            let Some(rest) = song.relative_path.strip_prefix(&current_dir) else {
                continue;
            };
            let Some(after) = rest.strip_prefix('/') else {
                continue;
            };
            after
        };

        if let Some((child_dir, rest_after_child)) = remainder.split_once('/') {
            let acc = folder_acc
                .entry(child_dir.to_string())
                .or_insert_with(|| ChildFolderAcc {
                    song_count: 0,
                    direct_song_count: 0,
                    total_duration_seconds: 0.0,
                    latest_added_at: None,
                    cover_song_ids: Vec::new(),
                    seen_cover_keys: HashSet::new(),
                });
            acc.song_count += 1;
            if !rest_after_child.contains('/') {
                acc.direct_song_count += 1;
            }
            if let Some(dur) = song.duration_seconds
                && dur.is_finite()
                && dur > 0.0
            {
                acc.total_duration_seconds += dur;
            }
            if !song.added_at.is_empty()
                && acc
                    .latest_added_at
                    .as_deref()
                    .is_none_or(|prev| song.added_at.as_str() > prev)
            {
                acc.latest_added_at = Some(song.added_at.clone());
            }
            if acc.cover_song_ids.len() < 4
                && let Some(ref cover_key) = entry.cover_dedup_key
                && acc.seen_cover_keys.insert(cover_key.clone())
            {
                acc.cover_song_ids.push(song.id);
            }
            if recursive {
                matched_songs.push(song);
            }
        } else {
            // 直接位于当前目录下的歌曲
            matched_songs.push(song);
        }
    }

    let subfolders = folder_acc
        .into_iter()
        .map(|(name, acc)| {
            let relative_dir = if current_dir.is_empty() {
                name.clone()
            } else {
                format!("{current_dir}/{name}")
            };
            let pinned_playlist_name = pinned_map.get(&(root.id, relative_dir.clone())).cloned();
            LibraryFolderItem {
                name,
                relative_dir,
                song_count: acc.song_count,
                direct_song_count: acc.direct_song_count,
                pinned_playlist_name,
                total_duration_seconds: acc.total_duration_seconds,
                updated_at: acc.latest_added_at,
                cover_song_ids: acc.cover_song_ids,
            }
        })
        .collect();

    let current_pinned_playlist_name = pinned_map.get(&(root.id, current_dir.clone())).cloned();

    Ok(LibraryFolderBrowseResponse {
        roots: root_summaries,
        current_root_id: Some(root.id),
        current_root_name,
        current_dir,
        parent_dir,
        recursive,
        current_pinned_playlist_name,
        subfolders,
        songs: matched_songs,
    })
}

/// 按文件夹歌单规则动态查询歌曲摘要列表（供 `PlaylistService::preview` 复用）。
pub async fn list_songs_for_folder(
    pool: &SqlitePool,
    library_repo: &LibraryRepository,
    spec: &FolderPlaylistSpec,
) -> MeloResult<Vec<SongRecord>> {
    let Some(root) = library_repo.get_library_root(spec.root_id).await? else {
        return Ok(Vec::new());
    };
    let dir = normalize_relative_dir(&spec.relative_dir)?;
    let root_songs = fetch_root_songs(pool, root.id, &root.path).await?;
    Ok(root_songs
        .into_iter()
        .filter(|e| matches_folder_dir(&e.summary.relative_path, &dir, spec.recursive))
        .map(|e| {
            let s = e.summary;
            SongRecord {
                id: s.id,
                title: s.title,
                artist: s.artist,
                album: s.album,
                duration_seconds: s.duration_seconds,
                lyrics: None,
                lyrics_source_kind: s.lyrics_source_kind,
                is_favorite: s.is_favorite,
                rating: s.rating,
                added_at: s.added_at,
                file_mtime: s.file_mtime,
                relative_path: Some(s.relative_path),
            }
        })
        .collect())
}

/// 按文件夹歌单规则动态查询播放队列条目（供 `PlaylistService::queue_items` 复用）。
pub async fn queue_items_for_folder(
    pool: &SqlitePool,
    library_repo: &LibraryRepository,
    spec: &FolderPlaylistSpec,
) -> MeloResult<Vec<QueueItem>> {
    let Some(root) = library_repo.get_library_root(spec.root_id).await? else {
        return Ok(Vec::new());
    };
    let dir = normalize_relative_dir(&spec.relative_dir)?;
    let root_songs = fetch_root_songs(pool, root.id, &root.path).await?;
    Ok(root_songs
        .into_iter()
        .filter(|e| matches_folder_dir(&e.summary.relative_path, &dir, spec.recursive))
        .map(|e| QueueItem {
            song_id: e.summary.id,
            path: e.abs_path,
            title: e.summary.title,
            duration_seconds: e.summary.duration_seconds,
        })
        .collect())
}

/// 统计文件夹歌单当前实时歌曲数量（供歌单列表计数复用）。
pub async fn count_songs_for_folder(
    pool: &SqlitePool,
    library_repo: &LibraryRepository,
    spec: &FolderPlaylistSpec,
) -> MeloResult<usize> {
    Ok(list_songs_for_folder(pool, library_repo, spec).await?.len())
}

/// 批量聚合多个文件夹歌单的曲目数、总时长、最新入库时间与最多 4 个去重封面曲目 ID（按 `root_id` 合并查询）。
///
/// # 参数
/// - `pool`：SQLite 连接池
/// - `library_repo`：曲库仓储
/// - `items`：`(playlist_name, FolderPlaylistSpec)` 列表
///
/// # 返回值
/// - `MeloResult<HashMap<String, FolderAggregateStats>>`：`playlist_name -> 文件夹实时聚合统计`
pub async fn summarize_folders_batch(
    pool: &SqlitePool,
    library_repo: &LibraryRepository,
    items: &[(String, FolderPlaylistSpec)],
) -> MeloResult<HashMap<String, FolderAggregateStats>> {
    let mut stats_map = HashMap::with_capacity(items.len());
    if items.is_empty() {
        return Ok(stats_map);
    }
    let mut by_root: HashMap<i64, Vec<(&str, String, bool)>> = HashMap::new();
    for (name, spec) in items {
        let dir = normalize_relative_dir(&spec.relative_dir).unwrap_or_default();
        by_root
            .entry(spec.root_id)
            .or_default()
            .push((name.as_str(), dir, spec.recursive));
    }
    for (root_id, group) in by_root {
        let Some(root) = library_repo.get_library_root(root_id).await? else {
            for (name, _, _) in group {
                stats_map.insert(name.to_string(), FolderAggregateStats::default());
            }
            continue;
        };
        let songs = fetch_root_songs(pool, root.id, &root.path).await?;
        for (name, dir, recursive) in group {
            let mut acc = FolderAggregateStats::default();
            let mut seen_covers: HashSet<&str> = HashSet::new();
            for entry in &songs {
                if !matches_folder_dir(&entry.summary.relative_path, &dir, recursive) {
                    continue;
                }
                acc.count += 1;
                if let Some(dur) = entry.summary.duration_seconds
                    && dur.is_finite()
                    && dur > 0.0
                {
                    acc.total_duration_seconds += dur;
                }
                if !entry.summary.added_at.is_empty()
                    && acc
                        .latest_added_at
                        .as_deref()
                        .is_none_or(|prev| entry.summary.added_at.as_str() > prev)
                {
                    acc.latest_added_at = Some(entry.summary.added_at.clone());
                }
                if acc.cover_song_ids.len() < 4
                    && let Some(ref key) = entry.cover_dedup_key
                    && seen_covers.insert(key.as_str())
                {
                    acc.cover_song_ids.push(entry.summary.id);
                }
            }
            stats_map.insert(name.to_string(), acc);
        }
    }
    Ok(stats_map)
}

/// 批量统计多个文件夹歌单的实时歌曲数（按 `root_id` 合并查询，避免 N 次重复扫库）。
///
/// # 参数
/// - `pool`：SQLite 连接池
/// - `library_repo`：曲库仓储
/// - `items`：`(playlist_name, FolderPlaylistSpec)` 列表
///
/// # 返回值
/// - `MeloResult<HashMap<String, usize>>`：`playlist_name -> 实时曲目数`
pub async fn count_songs_for_folders_batch(
    pool: &SqlitePool,
    library_repo: &LibraryRepository,
    items: &[(String, FolderPlaylistSpec)],
) -> MeloResult<HashMap<String, usize>> {
    let summary = summarize_folders_batch(pool, library_repo, items).await?;
    Ok(summary
        .into_iter()
        .map(|(name, stats)| (name, stats.count))
        .collect())
}
