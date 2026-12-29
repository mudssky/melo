use std::collections::{BTreeMap, HashMap};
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

/// 查询某个根目录下的全部歌曲及其规范化 `relative_path`。
async fn fetch_root_songs(
    pool: &SqlitePool,
    root_id: i64,
    root_path: &str,
) -> MeloResult<Vec<(FolderSongSummary, String)>> {
    let root_obj = Path::new(root_path);
    let rows = sqlx::query(
        "SELECT s.id, s.path, s.relative_path, s.title, a.name AS artist,
                s.duration_seconds, s.lyrics_source_kind, s.is_favorite, s.rating,
                s.added_at, s.file_mtime
         FROM songs s
         LEFT JOIN artists a ON a.id = s.artist_id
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
        let summary = FolderSongSummary {
            id: row.try_get("id").map_err(db_error)?,
            title: row.try_get("title").map_err(db_error)?,
            artist: row.try_get("artist").map_err(db_error)?,
            duration_seconds: row.try_get("duration_seconds").map_err(db_error)?,
            lyrics_source_kind: row.try_get("lyrics_source_kind").map_err(db_error)?,
            is_favorite: row.try_get::<i64, _>("is_favorite").map_err(db_error)? != 0,
            rating: u8::try_from(row.try_get::<i64, _>("rating").map_err(db_error)?).unwrap_or(0),
            added_at: row.try_get("added_at").map_err(db_error)?,
            file_mtime: row.try_get("file_mtime").map_err(db_error)?,
            relative_path: rel.clone(),
        };
        out.push((summary, abs_path));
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

    let root_songs = fetch_root_songs(pool, root.id, &root.path).await?;
    let mut folder_counts: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut matched_songs = Vec::new();

    for (song, _) in root_songs {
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
            let entry = folder_counts.entry(child_dir.to_string()).or_insert((0, 0));
            entry.0 += 1;
            if !rest_after_child.contains('/') {
                entry.1 += 1;
            }
            if recursive {
                matched_songs.push(song);
            }
        } else {
            // 直接位于当前目录下的歌曲
            matched_songs.push(song);
        }
    }

    let subfolders = folder_counts
        .into_iter()
        .map(|(name, (song_count, direct_song_count))| {
            let relative_dir = if current_dir.is_empty() {
                name.clone()
            } else {
                format!("{current_dir}/{name}")
            };
            let pinned_playlist_name = pinned_map.get(&(root.id, relative_dir.clone())).cloned();
            LibraryFolderItem {
                name,
                relative_dir,
                song_count,
                direct_song_count,
                pinned_playlist_name,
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
        .filter(|(s, _)| matches_folder_dir(&s.relative_path, &dir, spec.recursive))
        .map(|(s, _)| SongRecord {
            id: s.id,
            title: s.title,
            artist: s.artist,
            duration_seconds: s.duration_seconds,
            lyrics: None,
            lyrics_source_kind: s.lyrics_source_kind,
            is_favorite: s.is_favorite,
            rating: s.rating,
            added_at: s.added_at,
            file_mtime: s.file_mtime,
            relative_path: Some(s.relative_path),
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
        .filter(|(s, _)| matches_folder_dir(&s.relative_path, &dir, spec.recursive))
        .map(|(s, abs_path)| QueueItem {
            song_id: s.id,
            path: abs_path,
            title: s.title,
            duration_seconds: s.duration_seconds,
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
    let mut counts = HashMap::with_capacity(items.len());
    if items.is_empty() {
        return Ok(counts);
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
                counts.insert(name.to_string(), 0);
            }
            continue;
        };
        let songs = fetch_root_songs(pool, root.id, &root.path).await?;
        for (name, dir, recursive) in group {
            let count = songs
                .iter()
                .filter(|(s, _)| matches_folder_dir(&s.relative_path, &dir, recursive))
                .count();
            counts.insert(name.to_string(), count);
        }
    }
    Ok(counts)
}
