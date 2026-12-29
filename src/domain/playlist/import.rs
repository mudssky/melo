use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sqlx::{Row, SqlitePool};
use utoipa::ToSchema;

use crate::core::error::{MeloError, MeloResult};
use crate::domain::playlist::codec::{
    ParsedPlaylistEntry, PlaylistFileFormat, parse_playlist_content,
};

#[cfg(test)]
mod tests;

/// 导入单曲匹配状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum ImportMatchStatus {
    /// 唯一命中曲库中的一首歌曲。
    Matched,
    /// 命中多首候选歌曲，需要用户确认或补充前缀规则。
    Ambiguous,
    /// 曲库中未找到匹配歌曲。
    Missing,
}

/// 歧义候选歌曲摘要。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ImportMatchCandidate {
    /// 候选歌曲 ID。
    pub song_id: i64,
    /// 标题。
    pub title: String,
    /// 艺人名。
    pub artist: Option<String>,
    /// 相对路径（若已归属曲库根）。
    pub relative_path: Option<String>,
}

/// Dry-Run 预览中的单条匹配结果。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ImportPreviewEntry {
    /// 条目在原歌单中的 1-based 序号。
    pub index: usize,
    /// 原歌单中的路径或 URI。
    pub raw_path: Option<String>,
    /// 原歌单解析出的标题。
    pub raw_title: Option<String>,
    /// 原歌单解析出的艺人。
    pub raw_artist: Option<String>,
    /// 匹配状态。
    pub status: ImportMatchStatus,
    /// 命中方式（`audio_hash` / `path_exact` / `path_remap` / `filename` / `filename_stem` / `metadata` / `metadata_title`）。
    pub match_tier: Option<String>,
    /// 唯一命中时的歌曲 ID。
    pub matched_song_id: Option<i64>,
    /// 唯一命中时的歌曲标题。
    pub matched_title: Option<String>,
    /// 唯一命中时的艺人名。
    pub matched_artist: Option<String>,
    /// 唯一命中时的相对路径。
    pub matched_relative_path: Option<String>,
    /// 歧义时的候选列表（最多返回前 5 条）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<ImportMatchCandidate>,
}

/// 歌单导入 Dry-Run 预览结果。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PlaylistImportPreviewResult {
    /// 识别到的格式。
    pub format: PlaylistFileFormat,
    /// 建议导入后的歌单名（优先文件内 `#PLAYLIST`/`name`，其次文件名，最后兜底）。
    pub suggested_name: String,
    /// 解析出的可选描述。
    pub description: Option<String>,
    /// 原歌单总条目数。
    pub total_entries: usize,
    /// 成功匹配数。
    pub matched_count: usize,
    /// 歧义条目数。
    pub ambiguous_count: usize,
    /// 缺失条目数。
    pub missing_count: usize,
    /// 去重保序后的可入库歌曲 ID 列表。
    pub matched_song_ids: Vec<i64>,
    /// 逐条匹配明细。
    pub entries: Vec<ImportPreviewEntry>,
}

/// 跨平台路径重映射选项（供 Windows/macOS 旧路径歌单迁移）。
#[derive(Debug, Clone, Default)]
pub struct ImportMatchOptions {
    /// 可选旧前缀（如 `D:\BaiduSyncdisk\MusicLibrary`），匹配前优先剥离。
    pub path_prefix_from: Option<String>,
    /// 可选替换前缀（留空表示剥离为相对路径）。
    pub path_prefix_to: Option<String>,
}

/// 服务端目录中发现的歌单文件摘要。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ServerPlaylistFileEntry {
    /// 文件名（如 `VocaloidCN.m3u8`）。
    pub name: String,
    /// 服务端绝对路径。
    pub path: String,
    /// 探测到的格式。
    pub format: PlaylistFileFormat,
    /// 文件大小（字节）。
    pub size_bytes: u64,
}

#[derive(Debug, Clone)]
struct IndexedSong {
    id: i64,
    title: String,
    artist: Option<String>,
    relative_path: Option<String>,
}

/// 曲库内存匹配索引（单次导入/批量导入复用，避免 N+1 SQL 查询）。
pub struct TrackMatchIndex {
    songs: Vec<IndexedSong>,
    by_audio_hash: HashMap<String, Vec<usize>>,
    by_abs_path: HashMap<String, Vec<usize>>,
    by_rel_path: HashMap<String, Vec<usize>>,
    by_filename: HashMap<String, Vec<usize>>,
    by_stem: HashMap<String, Vec<usize>>,
    by_artist_title: HashMap<(String, String), Vec<usize>>,
    by_title: HashMap<String, Vec<usize>>,
}

impl TrackMatchIndex {
    /// 从 SQLite 一次性装载当前曲库匹配索引。
    ///
    /// # 参数
    /// - `pool`：SQLite 连接池
    ///
    /// # 返回值
    /// - `MeloResult<Self>`：构建完成的内存匹配索引
    pub async fn load(pool: &SqlitePool) -> MeloResult<Self> {
        let rows = sqlx::query(
            "SELECT s.id, s.path, s.relative_path, s.audio_hash, s.title, a.name AS artist
             FROM songs s
             LEFT JOIN artists a ON a.id = s.artist_id
             ORDER BY s.id ASC",
        )
        .fetch_all(pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        let mut index = Self {
            songs: Vec::with_capacity(rows.len()),
            by_audio_hash: HashMap::new(),
            by_abs_path: HashMap::new(),
            by_rel_path: HashMap::new(),
            by_filename: HashMap::new(),
            by_stem: HashMap::new(),
            by_artist_title: HashMap::new(),
            by_title: HashMap::new(),
        };

        for row in rows {
            let id: i64 = row
                .try_get("id")
                .map_err(|err| MeloError::Message(err.to_string()))?;
            let path: String = row
                .try_get("path")
                .map_err(|err| MeloError::Message(err.to_string()))?;
            let relative_path: Option<String> = row
                .try_get("relative_path")
                .map_err(|err| MeloError::Message(err.to_string()))?;
            let audio_hash: Option<String> = row
                .try_get("audio_hash")
                .map_err(|err| MeloError::Message(err.to_string()))?;
            let title: String = row
                .try_get("title")
                .map_err(|err| MeloError::Message(err.to_string()))?;
            let artist: Option<String> = row
                .try_get("artist")
                .map_err(|err| MeloError::Message(err.to_string()))?;

            let slot = index.songs.len();
            index.songs.push(IndexedSong {
                id,
                title: title.clone(),
                artist: artist.clone(),
                relative_path: relative_path.clone(),
            });

            if let Some(hash) = audio_hash
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                index
                    .by_audio_hash
                    .entry(hash.to_ascii_lowercase())
                    .or_default()
                    .push(slot);
            }

            let abs_norm = normalize_match_path(&path);
            if !abs_norm.is_empty() {
                index
                    .by_abs_path
                    .entry(abs_norm.clone())
                    .or_default()
                    .push(slot);
                if let Some((fname, stem)) = extract_filename_and_stem(&abs_norm) {
                    index.by_filename.entry(fname).or_default().push(slot);
                    if !stem.is_empty() {
                        index.by_stem.entry(stem).or_default().push(slot);
                    }
                }
            }

            if let Some(rel) = relative_path.as_deref() {
                let rel_norm = normalize_match_path(rel)
                    .trim_start_matches('/')
                    .to_string();
                if !rel_norm.is_empty() {
                    index.by_rel_path.entry(rel_norm).or_default().push(slot);
                }
            }

            let norm_title = normalize_text(&title);
            if !norm_title.is_empty() {
                index
                    .by_title
                    .entry(norm_title.clone())
                    .or_default()
                    .push(slot);
                if let Some(artist_str) = artist.as_deref() {
                    let norm_artist = normalize_text(artist_str);
                    if !norm_artist.is_empty() {
                        index
                            .by_artist_title
                            .entry((norm_artist, norm_title))
                            .or_default()
                            .push(slot);
                    }
                }
            }
        }

        Ok(index)
    }

    /// 对解析后的歌单执行 Dry-Run 匹配并产出完整预览结果。
    ///
    /// # 参数
    /// - `content`：歌单原始文本
    /// - `explicit_format`：显式格式（`None` 时自动探测）
    /// - `file_name`：可选原始文件名
    /// - `options`：路径前缀重映射选项
    ///
    /// # 返回值
    /// - `MeloResult<PlaylistImportPreviewResult>`：完整 Dry-Run 匹配预览
    pub fn preview_content(
        &self,
        content: &str,
        explicit_format: Option<PlaylistFileFormat>,
        file_name: Option<&str>,
        options: &ImportMatchOptions,
    ) -> MeloResult<PlaylistImportPreviewResult> {
        let parsed = parse_playlist_content(content, explicit_format, file_name)?;
        let suggested_name = parsed
            .name
            .clone()
            .filter(|n| !n.trim().is_empty())
            .or_else(|| {
                file_name
                    .and_then(|f| Path::new(f).file_stem())
                    .and_then(|s| s.to_str())
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or_else(|| "导入歌单".to_string());

        let mut entries = Vec::with_capacity(parsed.entries.len());
        let mut matched_song_ids = Vec::new();
        let mut seen_ids = HashSet::new();
        let mut matched_count = 0usize;
        let mut ambiguous_count = 0usize;
        let mut missing_count = 0usize;

        for (idx, entry) in parsed.entries.iter().enumerate() {
            let preview_item = self.match_entry(idx + 1, entry, options);
            match preview_item.status {
                ImportMatchStatus::Matched => {
                    matched_count += 1;
                    if let Some(song_id) = preview_item.matched_song_id
                        && seen_ids.insert(song_id)
                    {
                        matched_song_ids.push(song_id);
                    }
                }
                ImportMatchStatus::Ambiguous => ambiguous_count += 1,
                ImportMatchStatus::Missing => missing_count += 1,
            }
            entries.push(preview_item);
        }

        Ok(PlaylistImportPreviewResult {
            format: parsed.format,
            suggested_name,
            description: parsed.description,
            total_entries: entries.len(),
            matched_count,
            ambiguous_count,
            missing_count,
            matched_song_ids,
            entries,
        })
    }

    fn match_entry(
        &self,
        index: usize,
        entry: &ParsedPlaylistEntry,
        options: &ImportMatchOptions,
    ) -> ImportPreviewEntry {
        let mut ambiguous_fallback: Option<(&'static str, Vec<usize>)> = None;

        // Tier 0: audio_hash（Melo JSON 无损往返）
        if let Some(hash) = entry
            .audio_hash
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            && let Some(slots) = self.by_audio_hash.get(&hash.to_ascii_lowercase())
            && let Some(slot) = self.pick_by_hash_and_path(slots, entry.raw_path.as_deref())
        {
            return self.build_matched(index, entry, "audio_hash", slot);
        }

        // 预处理路径（file:// URI 百分号解码 + 反斜杠归一 + 可选前缀替换）
        let normalized_raw = entry.raw_path.as_deref().map(normalize_match_path);
        let remapped_path = normalized_raw
            .as_deref()
            .and_then(|p| apply_prefix_remap(p, options));

        // Tier 1: 精确绝对路径 / 相对路径 / 用户显式前缀映射
        for candidate_path in [remapped_path.as_deref(), normalized_raw.as_deref()]
            .into_iter()
            .flatten()
        {
            if let Some(slots) = self.by_abs_path.get(candidate_path) {
                match self.resolve_slots(index, entry, "path_exact", slots) {
                    Ok(item) => return item,
                    Err(cand) => ambiguous_fallback.get_or_insert(("path_exact", cand)),
                };
            }
            let rel_candidate = candidate_path
                .trim_start_matches("./")
                .trim_start_matches('/');
            if let Some(slots) = self.by_rel_path.get(rel_candidate) {
                match self.resolve_slots(index, entry, "path_exact", slots) {
                    Ok(item) => return item,
                    Err(cand) => ambiguous_fallback.get_or_insert(("path_exact", cand)),
                };
            }
        }

        // Tier 2: 自动剥离旧盘符/同步盘前缀，按 ≥2 段后缀匹配曲库 relative_path
        // 例如 `d:/baidusyncdisk/musiclibrary/vocaloidcn/赤伶.flac` 自动命中 `vocaloidcn/赤伶.flac`
        if let Some(path_str) = remapped_path.as_deref().or(normalized_raw.as_deref()) {
            let trimmed = path_str.trim_start_matches('/');
            let segments: Vec<&str> = trimmed.split('/').filter(|s| !s.is_empty()).collect();
            if segments.len() >= 2 {
                for start in 1..segments.len() {
                    if segments.len() - start < 2 {
                        break;
                    }
                    let suffix = segments[start..].join("/");
                    if let Some(slots) = self.by_rel_path.get(&suffix) {
                        match self.resolve_slots(index, entry, "path_remap", slots) {
                            Ok(item) => return item,
                            Err(cand) => ambiguous_fallback.get_or_insert(("path_remap", cand)),
                        };
                    }
                }
            }
        }

        // Tier 3: 唯一文件名 / 去扩展名匹配（兼容 .mp3 升级为 .flac）
        if let Some(path_str) = normalized_raw.as_deref()
            && let Some((fname, stem)) = extract_filename_and_stem(path_str)
        {
            if let Some(slots) = self.by_filename.get(&fname) {
                match self.resolve_slots(index, entry, "filename", slots) {
                    Ok(item) => return item,
                    Err(cand) => ambiguous_fallback.get_or_insert(("filename", cand)),
                };
            }
            if !stem.is_empty()
                && let Some(slots) = self.by_stem.get(&stem)
            {
                match self.resolve_slots(index, entry, "filename_stem", slots) {
                    Ok(item) => return item,
                    Err(cand) => ambiguous_fallback.get_or_insert(("filename_stem", cand)),
                };
            }
        }

        // Tier 4: 规范化元数据匹配（artist + title，其次唯一 title）
        if let Some(title_raw) = entry.title.as_deref() {
            let norm_title = normalize_text(title_raw);
            if !norm_title.is_empty() {
                if let Some(artist_raw) = entry.artist.as_deref() {
                    let norm_artist = normalize_text(artist_raw);
                    if !norm_artist.is_empty()
                        && let Some(slots) =
                            self.by_artist_title.get(&(norm_artist, norm_title.clone()))
                    {
                        match self.resolve_slots(index, entry, "metadata", slots) {
                            Ok(item) => return item,
                            Err(cand) => ambiguous_fallback.get_or_insert(("metadata", cand)),
                        };
                    }
                }
                if let Some(slots) = self.by_title.get(&norm_title) {
                    match self.resolve_slots(index, entry, "metadata_title", slots) {
                        Ok(item) => return item,
                        Err(cand) => ambiguous_fallback.get_or_insert(("metadata_title", cand)),
                    };
                }
            }
        }

        if let Some((tier, slots)) = ambiguous_fallback {
            return self.build_ambiguous(index, entry, tier, &slots);
        }

        ImportPreviewEntry {
            index,
            raw_path: entry.raw_path.clone(),
            raw_title: entry.title.clone(),
            raw_artist: entry.artist.clone(),
            status: ImportMatchStatus::Missing,
            match_tier: None,
            matched_song_id: None,
            matched_title: None,
            matched_artist: None,
            matched_relative_path: None,
            candidates: Vec::new(),
        }
    }

    fn pick_by_hash_and_path(&self, slots: &[usize], raw_path: Option<&str>) -> Option<usize> {
        if slots.len() == 1 {
            return Some(slots[0]);
        }
        if let Some(path) = raw_path.map(normalize_match_path) {
            let rel = path.trim_start_matches('/');
            if let Some(&slot) = slots.iter().find(|&&s| {
                self.songs[s]
                    .relative_path
                    .as_deref()
                    .is_some_and(|r| normalize_match_path(r).trim_start_matches('/') == rel)
            }) {
                return Some(slot);
            }
        }
        slots.first().copied()
    }

    fn resolve_slots(
        &self,
        index: usize,
        entry: &ParsedPlaylistEntry,
        tier: &'static str,
        slots: &[usize],
    ) -> Result<ImportPreviewEntry, Vec<usize>> {
        if slots.len() == 1 {
            Ok(self.build_matched(index, entry, tier, slots[0]))
        } else {
            Err(slots.to_vec())
        }
    }

    fn build_matched(
        &self,
        index: usize,
        entry: &ParsedPlaylistEntry,
        tier: &'static str,
        slot: usize,
    ) -> ImportPreviewEntry {
        let song = &self.songs[slot];
        ImportPreviewEntry {
            index,
            raw_path: entry.raw_path.clone(),
            raw_title: entry.title.clone(),
            raw_artist: entry.artist.clone(),
            status: ImportMatchStatus::Matched,
            match_tier: Some(tier.to_string()),
            matched_song_id: Some(song.id),
            matched_title: Some(song.title.clone()),
            matched_artist: song.artist.clone(),
            matched_relative_path: song.relative_path.clone(),
            candidates: Vec::new(),
        }
    }

    fn build_ambiguous(
        &self,
        index: usize,
        entry: &ParsedPlaylistEntry,
        tier: &'static str,
        slots: &[usize],
    ) -> ImportPreviewEntry {
        let candidates = slots
            .iter()
            .take(5)
            .map(|&slot| {
                let song = &self.songs[slot];
                ImportMatchCandidate {
                    song_id: song.id,
                    title: song.title.clone(),
                    artist: song.artist.clone(),
                    relative_path: song.relative_path.clone(),
                }
            })
            .collect();
        ImportPreviewEntry {
            index,
            raw_path: entry.raw_path.clone(),
            raw_title: entry.title.clone(),
            raw_artist: entry.artist.clone(),
            status: ImportMatchStatus::Ambiguous,
            match_tier: Some(tier.to_string()),
            matched_song_id: None,
            matched_title: None,
            matched_artist: None,
            matched_relative_path: None,
            candidates,
        }
    }
}

/// 扫描服务端目录内可直接导入的歌单文件列表（不递归，跳过隐藏文件）。
///
/// # 参数
/// - `dir`：已通过白名单校验的服务端目录路径
///
/// # 返回值
/// - `Vec<ServerPlaylistFileEntry>`：按文件名排序的歌单文件列表
pub fn discover_playlist_files(dir: &Path) -> Vec<ServerPlaylistFileEntry> {
    let Ok(read_dir) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files = Vec::new();
    for entry in read_dir.flatten() {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let path: PathBuf = entry.path();
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        let Some(format) = PlaylistFileFormat::parse_str(ext) else {
            continue;
        };
        files.push(ServerPlaylistFileEntry {
            name,
            path: path.to_string_lossy().into_owned(),
            format,
            size_bytes: meta.len(),
        });
    }
    files.sort_by_key(|f| f.name.to_ascii_lowercase());
    files
}

/// 百分号解码 `file://` URI 路径（兼容 UTF-8 中文编码）。
fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(val) = u8::from_str_radix(hex, 16)
        {
            out.push(val);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_string())
}

/// 将任意平台路径或 `file://` URI 规范化为统一小写 POSIX `/` 路径用于匹配。
pub(crate) fn normalize_match_path(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    if let Some(rest) = s
        .strip_prefix("file:///")
        .or_else(|| s.strip_prefix("FILE:///"))
    {
        let decoded = percent_decode(rest);
        // Windows file:///D:/... 不补前导 /；Unix file:///mnt/... 补回前导 /
        if decoded.as_bytes().get(1) == Some(&b':') {
            s = decoded;
        } else {
            s = format!("/{decoded}");
        }
    } else if let Some(rest) = s
        .strip_prefix("file://")
        .or_else(|| s.strip_prefix("FILE://"))
    {
        s = percent_decode(rest);
    }

    let replaced = s.replace('\\', "/");
    let mut collapsed = String::with_capacity(replaced.len());
    let mut prev_slash = false;
    for ch in replaced.chars() {
        if ch == '/' {
            if !prev_slash {
                collapsed.push('/');
            }
            prev_slash = true;
        } else {
            collapsed.push(ch);
            prev_slash = false;
        }
    }
    collapsed.trim().to_lowercase()
}

fn apply_prefix_remap(path: &str, options: &ImportMatchOptions) -> Option<String> {
    let from = options
        .path_prefix_from
        .as_deref()
        .map(normalize_match_path)
        .filter(|s| !s.is_empty())?;
    let from_trimmed = from.trim_end_matches('/');
    let rest = path.strip_prefix(from_trimmed)?;
    let rest_clean = rest.trim_start_matches('/');
    match options
        .path_prefix_to
        .as_deref()
        .map(normalize_match_path)
        .filter(|s| !s.is_empty())
    {
        Some(to) => Some(format!("{}/{}", to.trim_end_matches('/'), rest_clean)),
        None => Some(rest_clean.to_string()),
    }
}

fn extract_filename_and_stem(norm_path: &str) -> Option<(String, String)> {
    let fname = norm_path.rsplit('/').next()?.trim();
    if fname.is_empty() {
        return None;
    }
    let stem = match fname.rsplit_once('.') {
        Some((s, _)) if !s.is_empty() => s.to_string(),
        _ => fname.to_string(),
    };
    Some((fname.to_string(), stem))
}

/// 规范化文本用于元数据匹配（转小写并仅保留字母/数字/非 ASCII 字符）。
fn normalize_text(raw: &str) -> String {
    raw.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}
