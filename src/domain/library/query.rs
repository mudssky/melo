use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::domain::playlist::query::SmartQuery;

#[cfg(test)]
mod tests;

/// 曲目列表统一排序维度（供曲库分页、文件夹与歌单详情及后端视图偏好共用）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TrackSortBy {
    /// 视图默认顺序（全部歌曲按入库倒序或 ID；文件夹按路径；歌单按成员位置）。
    #[default]
    Default,
    /// 加入时间（`songs.added_at`，老歌已由 migration 回填为 `file_mtime`）。
    AddedAt,
    /// 磁盘文件最后修改时间（`songs.file_mtime`）。
    FileMtime,
    /// 曲目标题（不区分大小写）。
    Title,
    /// 艺人名（不区分大小写，空艺人排后）。
    Artist,
    /// 半星评分（同分优先红心喜欢）。
    Rating,
    /// 歌曲时长（秒）。
    Duration,
    /// 相对路径 / 文件名。
    Path,
}

impl TrackSortBy {
    /// 从字符串解析排序字段（忽略大小写与空白）。
    ///
    /// # 参数
    /// - `raw`：排序字段名
    ///
    /// # 返回值
    /// - `Option<Self>`：合法枚举值
    pub fn parse_str(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "default" => Some(Self::Default),
            "added_at" | "added" => Some(Self::AddedAt),
            "file_mtime" | "mtime" => Some(Self::FileMtime),
            "title" => Some(Self::Title),
            "artist" => Some(Self::Artist),
            "rating" => Some(Self::Rating),
            "duration" | "duration_seconds" => Some(Self::Duration),
            "path" | "relative_path" => Some(Self::Path),
            _ => None,
        }
    }

    /// 返回标准持久化字符串标识。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::AddedAt => "added_at",
            Self::FileMtime => "file_mtime",
            Self::Title => "title",
            Self::Artist => "artist",
            Self::Rating => "rating",
            Self::Duration => "duration",
            Self::Path => "path",
        }
    }
}

/// 排序方向枚举。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum SortOrder {
    /// 升序（A → Z、短 → 长、旧 → 新）。
    #[default]
    Asc,
    /// 降序（Z → A、长 → 短、新 → 旧）。
    Desc,
}

impl SortOrder {
    /// 从字符串解析排序方向。
    ///
    /// # 参数
    /// - `raw`：`asc` 或 `desc`
    ///
    /// # 返回值
    /// - `Option<Self>`：合法排序方向
    pub fn parse_str(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "asc" => Some(Self::Asc),
            "desc" => Some(Self::Desc),
            _ => None,
        }
    }

    /// 返回标准小写文本。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Asc => "asc",
            Self::Desc => "desc",
        }
    }
}

/// 根据强类型排序枚举构造无注入风险的 SQLite `ORDER BY` 表达式（始终以 `songs.id` 作为稳定兜底键）。
///
/// # 参数
/// - `sort_by`：排序维度
/// - `sort_order`：升序或降序
///
/// # 返回值
/// - `&'static str`：可直接拼接在 `ORDER BY ` 后的静态 SQL 片段
pub fn build_song_order_sql(sort_by: TrackSortBy, sort_order: SortOrder) -> &'static str {
    match (sort_by, sort_order) {
        (TrackSortBy::Default, SortOrder::Asc) => "songs.id ASC",
        (TrackSortBy::Default, SortOrder::Desc) => "songs.id DESC",
        (TrackSortBy::AddedAt, SortOrder::Asc) => "songs.added_at ASC, songs.id ASC",
        (TrackSortBy::AddedAt, SortOrder::Desc) => "songs.added_at DESC, songs.id DESC",
        (TrackSortBy::FileMtime, SortOrder::Asc) => "songs.file_mtime ASC, songs.id ASC",
        (TrackSortBy::FileMtime, SortOrder::Desc) => "songs.file_mtime DESC, songs.id DESC",
        (TrackSortBy::Title, SortOrder::Asc) => "LOWER(songs.title) ASC, songs.id ASC",
        (TrackSortBy::Title, SortOrder::Desc) => "LOWER(songs.title) DESC, songs.id DESC",
        (TrackSortBy::Artist, SortOrder::Asc) => {
            "CASE WHEN artists.name IS NULL OR artists.name = '' THEN 1 ELSE 0 END ASC, LOWER(COALESCE(artists.name, '')) ASC, LOWER(songs.title) ASC, songs.id ASC"
        }
        (TrackSortBy::Artist, SortOrder::Desc) => {
            "CASE WHEN artists.name IS NULL OR artists.name = '' THEN 1 ELSE 0 END ASC, LOWER(COALESCE(artists.name, '')) DESC, LOWER(songs.title) ASC, songs.id DESC"
        }
        (TrackSortBy::Rating, SortOrder::Asc) => {
            "songs.rating ASC, songs.is_favorite ASC, LOWER(songs.title) ASC, songs.id ASC"
        }
        (TrackSortBy::Rating, SortOrder::Desc) => {
            "songs.rating DESC, songs.is_favorite DESC, LOWER(songs.title) ASC, songs.id ASC"
        }
        (TrackSortBy::Duration, SortOrder::Asc) => {
            "CASE WHEN songs.duration_seconds IS NULL THEN 1 ELSE 0 END ASC, songs.duration_seconds ASC, songs.id ASC"
        }
        (TrackSortBy::Duration, SortOrder::Desc) => {
            "CASE WHEN songs.duration_seconds IS NULL THEN 1 ELSE 0 END ASC, songs.duration_seconds DESC, songs.id DESC"
        }
        (TrackSortBy::Path, SortOrder::Asc) => {
            "LOWER(COALESCE(songs.relative_path, songs.path)) ASC, songs.id ASC"
        }
        (TrackSortBy::Path, SortOrder::Desc) => {
            "LOWER(COALESCE(songs.relative_path, songs.path)) DESC, songs.id DESC"
        }
    }
}

/// 将结构化查询转换成 SQLite where 子句和参数列表。
///
/// # 参数
/// - `query`：结构化 smart query
///
/// # 返回
/// - `(String, Vec<String>)`：where 子句与参数
pub fn build_song_search_sql(query: &SmartQuery) -> (String, Vec<String>) {
    let mut clauses = Vec::new();
    let mut params = Vec::new();

    if let Some(artist) = &query.artist {
        clauses.push("artists.name LIKE ?".to_string());
        params.push(format!("%{artist}%"));
    }
    if let Some(album) = &query.album {
        clauses.push("albums.title LIKE ?".to_string());
        params.push(format!("%{album}%"));
    }
    if let Some(genre) = &query.genre {
        clauses.push("songs.genre LIKE ?".to_string());
        params.push(format!("%{genre}%"));
    }
    if let Some(start) = query.year_start {
        clauses.push("albums.year >= ?".to_string());
        params.push(start.to_string());
    }
    if let Some(end) = query.year_end {
        clauses.push("albums.year <= ?".to_string());
        params.push(end.to_string());
    }
    if let Some(fav) = query.favorite {
        clauses.push("songs.is_favorite = ?".to_string());
        params.push(if fav { "1" } else { "0" }.to_string());
    }
    if let Some(min_rating) = query.min_rating {
        clauses.push("songs.rating >= ?".to_string());
        params.push(min_rating.to_string());
    }
    if let Some(max_rating) = query.max_rating {
        clauses.push("songs.rating <= ?".to_string());
        params.push(max_rating.to_string());
    }
    for term in &query.free_text {
        // FTS5 trigram 为至少三个字符的子串提供 LIKE 候选；短词仍直接扫描，
        // 避免两个虚表全扫描。艺人和专辑从各自的维表检索，不复制进歌曲。
        let clause = if term.chars().count() >= 3 {
            "(songs.id IN (SELECT rowid FROM songs_fts WHERE title LIKE ?
                        UNION ALL SELECT rowid FROM songs_fts WHERE lyrics LIKE ?)
              OR songs.artist_id IN (SELECT id FROM artists WHERE name LIKE ?)
              OR songs.album_id IN (SELECT id FROM albums WHERE title LIKE ?))"
        } else {
            "(songs.title LIKE ? OR artists.name LIKE ? OR albums.title LIKE ? OR COALESCE(songs.lyrics, '') LIKE ?)"
        };
        clauses.push(clause.to_string());
        for _ in 0..4 {
            params.push(format!("%{term}%"));
        }
    }

    let where_sql = if clauses.is_empty() {
        "1 = 1".to_string()
    } else {
        clauses.join(" AND ")
    };

    (where_sql, params)
}
