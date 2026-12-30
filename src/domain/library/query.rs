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
    /// 节拍速度（BPM，缺失 BPM 排后）。
    Bpm,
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
            "bpm" => Some(Self::Bpm),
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
            Self::Bpm => "bpm",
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
            "artists.name IS NULL ASC, LOWER(COALESCE(artists.name, '')) ASC, LOWER(songs.title) ASC, songs.id ASC"
        }
        (TrackSortBy::Artist, SortOrder::Desc) => {
            "artists.name IS NULL ASC, LOWER(COALESCE(artists.name, '')) DESC, LOWER(songs.title) ASC, songs.id DESC"
        }
        (TrackSortBy::Rating, SortOrder::Asc) => {
            "songs.rating ASC, songs.is_favorite ASC, songs.id ASC"
        }
        (TrackSortBy::Rating, SortOrder::Desc) => {
            "songs.rating DESC, songs.is_favorite DESC, songs.id DESC"
        }
        (TrackSortBy::Duration, SortOrder::Asc) => {
            "songs.duration_seconds IS NULL ASC, songs.duration_seconds ASC, songs.id ASC"
        }
        (TrackSortBy::Duration, SortOrder::Desc) => {
            "songs.duration_seconds IS NULL ASC, songs.duration_seconds DESC, songs.id DESC"
        }
        (TrackSortBy::Path, SortOrder::Asc) => {
            "LOWER(COALESCE(songs.relative_path, songs.path)) ASC, songs.id ASC"
        }
        (TrackSortBy::Path, SortOrder::Desc) => {
            "LOWER(COALESCE(songs.relative_path, songs.path)) DESC, songs.id DESC"
        }
        (TrackSortBy::Bpm, SortOrder::Asc) => "songs.bpm IS NULL ASC, songs.bpm ASC, songs.id ASC",
        (TrackSortBy::Bpm, SortOrder::Desc) => {
            "songs.bpm IS NULL ASC, songs.bpm DESC, songs.id DESC"
        }
    }
}

/// 构造 SQLite 歌曲检索 SQL 片段与参数（覆盖标准扩展列、层级自定义标签与自定义 KV 字段）。
///
/// # 参数
/// - `query`：结构化查询
///
/// # 返回值
/// - `(String, Vec<String>)`：`WHERE` 条件子句与按顺序绑定的参数列表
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
        clauses.push("COALESCE(songs.year, albums.year) >= CAST(? AS INTEGER)".to_string());
        params.push(start.to_string());
    }
    if let Some(end) = query.year_end {
        clauses.push("COALESCE(songs.year, albums.year) <= CAST(? AS INTEGER)".to_string());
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
    if let Some(min_bpm) = query.min_bpm {
        clauses.push("songs.bpm >= ?".to_string());
        params.push(min_bpm.to_string());
    }
    if let Some(max_bpm) = query.max_bpm {
        clauses.push("songs.bpm <= ?".to_string());
        params.push(max_bpm.to_string());
    }
    if let Some(language) = &query.language {
        clauses.push("LOWER(COALESCE(songs.language, '')) LIKE LOWER(?)".to_string());
        params.push(format!("%{language}%"));
    }
    if let Some(grouping) = &query.grouping {
        clauses.push("LOWER(COALESCE(songs.grouping, '')) LIKE LOWER(?)".to_string());
        params.push(format!("%{grouping}%"));
    }
    if let Some(format) = &query.format {
        clauses.push("LOWER(COALESCE(songs.format, '')) = LOWER(?)".to_string());
        params.push(format.clone());
    }
    if let Some(dir) = &query.dir {
        clauses.push("LOWER(COALESCE(songs.relative_path, songs.path)) LIKE LOWER(?)".to_string());
        params.push(format!("%{dir}%"));
    }
    if let Some(composer) = &query.composer {
        clauses.push("LOWER(COALESCE(songs.composer, '')) LIKE LOWER(?)".to_string());
        params.push(format!("%{composer}%"));
    }
    if let Some(lyricist) = &query.lyricist {
        clauses.push("LOWER(COALESCE(songs.lyricist, '')) LIKE LOWER(?)".to_string());
        params.push(format!("%{lyricist}%"));
    }
    if let Some(arranger) = &query.arranger {
        clauses.push("LOWER(COALESCE(songs.arranger, '')) LIKE LOWER(?)".to_string());
        params.push(format!("%{arranger}%"));
    }
    if let Some(comment) = &query.comment {
        clauses.push("LOWER(COALESCE(songs.comment, '')) LIKE LOWER(?)".to_string());
        params.push(format!("%{comment}%"));
    }

    // 自定义标签包含（支持层级前缀：tag:Vtuber 匹配 Vtuber 与 Vtuber/*）
    for tag in &query.include_tags {
        let norm = tag.trim().to_lowercase();
        if norm.is_empty() {
            continue;
        }
        clauses.push(
            "EXISTS (SELECT 1 FROM song_tags st INNER JOIN tags t ON t.id = st.tag_id \
             WHERE st.song_id = songs.id AND (t.normalized_name = ? OR t.normalized_name LIKE ?))"
                .to_string(),
        );
        params.push(norm.clone());
        params.push(format!("{norm}/%"));
    }

    // 自定义标签排除（同样支持层级前缀排除）
    for tag in &query.exclude_tags {
        let norm = tag.trim().to_lowercase();
        if norm.is_empty() {
            continue;
        }
        clauses.push(
            "NOT EXISTS (SELECT 1 FROM song_tags st INNER JOIN tags t ON t.id = st.tag_id \
             WHERE st.song_id = songs.id AND (t.normalized_name = ? OR t.normalized_name LIKE ?))"
                .to_string(),
        );
        params.push(norm.clone());
        params.push(format!("{norm}/%"));
    }

    // 自定义 KV 灵活字段过滤
    for (field_key, field_val) in &query.custom_fields {
        clauses.push(
            "EXISTS (SELECT 1 FROM song_custom_fields scf \
             WHERE scf.song_id = songs.id AND scf.field_key = ? AND LOWER(scf.field_value) LIKE LOWER(?))"
                .to_string(),
        );
        params.push(field_key.to_ascii_lowercase());
        params.push(format!("%{field_val}%"));
    }

    // 显式歌词正文检索（lyrics: / lrc:）：长词走 FTS5 trigram 加速，短词直接匹配清洗后的纯文本列
    for lyric_term in &query.lyrics {
        let trimmed = lyric_term.trim();
        if trimmed.is_empty() {
            continue;
        }
        let clause = if trimmed.chars().count() >= 3 {
            "songs.id IN (SELECT rowid FROM songs_fts WHERE lyrics LIKE ?)"
        } else {
            "COALESCE(NULLIF(songs.lyrics_plain, ''), songs.lyrics, '') LIKE ?"
        };
        clauses.push(clause.to_string());
        params.push(format!("%{trimmed}%"));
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
            "(songs.title LIKE ? OR artists.name LIKE ? OR albums.title LIKE ? OR COALESCE(NULLIF(songs.lyrics_plain, ''), songs.lyrics, '') LIKE ?)"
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
