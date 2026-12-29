use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::core::error::{MeloError, MeloResult};

#[cfg(test)]
mod tests;

/// 歌单导入/导出支持的格式枚举。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum PlaylistFileFormat {
    /// M3U / M3U8（含 `#EXTM3U` / `#EXTINF` / `#PLAYLIST`，默认 UTF-8 导出）。
    M3u8,
    /// Melo 自身无损 JSON 备份格式（含 `audio_hash`、`relative_path` 与完整元信息）。
    Json,
    /// PLS（Winamp / MPD / 电台 INI 风格）。
    Pls,
    /// XSPF（VLC / Clementine / Strawberry 标准 XML 歌单）。
    Xspf,
    /// CSV（Exportify / Soundiiz / 网易云 / QQ 音乐第三方导出通用迁移桥）。
    Csv,
}

impl PlaylistFileFormat {
    /// 从字符串解析格式标识（支持大小写与常见别名，如 `m3u` → `M3u8`）。
    ///
    /// # 参数
    /// - `raw`：格式名或扩展名
    ///
    /// # 返回值
    /// - `Option<Self>`：识别到的格式
    pub fn parse_str(raw: &str) -> Option<Self> {
        match raw
            .trim()
            .trim_start_matches('.')
            .to_ascii_lowercase()
            .as_str()
        {
            "m3u" | "m3u8" => Some(Self::M3u8),
            "json" => Some(Self::Json),
            "pls" => Some(Self::Pls),
            "xspf" => Some(Self::Xspf),
            "csv" => Some(Self::Csv),
            _ => None,
        }
    }

    /// 结合文件名扩展名与正文特征自动探测歌单格式。
    ///
    /// # 参数
    /// - `file_name`：可选文件名（用于优先按扩展名识别）
    /// - `content`：歌单文本内容
    ///
    /// # 返回值
    /// - `Self`：探测到的格式（兜底为 `M3u8`）
    pub fn detect(file_name: Option<&str>, content: &str) -> Self {
        if let Some(name) = file_name
            && let Some(ext) = std::path::Path::new(name)
                .extension()
                .and_then(|e| e.to_str())
            && let Some(fmt) = Self::parse_str(ext)
        {
            return fmt;
        }
        let trimmed = content.trim_start_matches('\u{feff}').trim_start();
        // 先于 JSON 数组判断，避免 `[playlist]` 被 `[` 误判为 JSON
        if trimmed.len() >= 10 && trimmed[..10].eq_ignore_ascii_case("[playlist]") {
            return Self::Pls;
        }
        if trimmed.starts_with('{') || trimmed.starts_with('[') {
            return Self::Json;
        }
        if trimmed.starts_with("<?xml") || trimmed.contains("<playlist") {
            return Self::Xspf;
        }
        if let Some(first_line) = trimmed.lines().next() {
            let lower = first_line.to_ascii_lowercase();
            if !lower.starts_with('#')
                && first_line.contains(',')
                && (lower.contains("title")
                    || lower.contains("artist")
                    || lower.contains("track")
                    || lower.contains("path")
                    || first_line.contains("歌名")
                    || first_line.contains("标题")
                    || first_line.contains("歌手"))
            {
                return Self::Csv;
            }
        }
        Self::M3u8
    }

    /// 返回标准小写格式名。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::M3u8 => "m3u8",
            Self::Json => "json",
            Self::Pls => "pls",
            Self::Xspf => "xspf",
            Self::Csv => "csv",
        }
    }

    /// 返回下载导出时的文件扩展名。
    pub fn extension(self) -> &'static str {
        self.as_str()
    }

    /// 返回导出响应的 HTTP `Content-Type`。
    pub fn content_type(self) -> &'static str {
        match self {
            Self::M3u8 => "audio/x-mpegurl; charset=utf-8",
            Self::Json => "application/json; charset=utf-8",
            Self::Pls => "audio/x-scpls; charset=utf-8",
            Self::Xspf => "application/xspf+xml; charset=utf-8",
            Self::Csv => "text/csv; charset=utf-8",
        }
    }
}

/// 导出歌单时的路径写入策略。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum ExportPathMode {
    /// 相对曲库根路径（POSIX `/` 分隔，换设备/换系统不易失效，推荐默认）。
    #[default]
    Relative,
    /// 服务端绝对路径。
    Absolute,
}

impl ExportPathMode {
    /// 解析可选查询参数；缺省返回 `Relative`。
    pub fn parse_optional(raw: Option<&str>) -> Result<Self, &'static str> {
        let Some(v) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
            return Ok(Self::Relative);
        };
        match v.to_ascii_lowercase().as_str() {
            "relative" => Ok(Self::Relative),
            "absolute" => Ok(Self::Absolute),
            _ => Err("invalid_export_path_mode"),
        }
    }
}

/// 解析出的单条歌单曲目候选（统一抽象 5 种外部格式）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParsedPlaylistEntry {
    /// 原始路径或 URI（若格式提供）。
    pub raw_path: Option<String>,
    /// 曲目标题。
    pub title: Option<String>,
    /// 艺人名。
    pub artist: Option<String>,
    /// 专辑名。
    pub album: Option<String>,
    /// 时长（秒）。
    pub duration_seconds: Option<f64>,
    /// Melo JSON 携带的音频本体指纹（用于 100% 无损往返匹配）。
    pub audio_hash: Option<String>,
}

/// 歌单文件解析产物。
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedPlaylist {
    /// 实际解析使用的格式。
    pub format: PlaylistFileFormat,
    /// 文件内声明的歌单标题（如 `#PLAYLIST:` / `<title>` / JSON `name`）。
    pub name: Option<String>,
    /// 可选歌单简介。
    pub description: Option<String>,
    /// 按顺序提取的曲目条目列表。
    pub entries: Vec<ParsedPlaylistEntry>,
}

/// 导出单首歌曲时所需的完整字段集合。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportSongRecord {
    /// 歌曲 ID。
    pub id: i64,
    /// 标题。
    pub title: String,
    /// 艺人名。
    pub artist: Option<String>,
    /// 专辑名。
    pub album: Option<String>,
    /// 时长（秒）。
    pub duration_seconds: Option<f64>,
    /// 服务端绝对路径。
    pub path: String,
    /// 相对曲库根路径（POSIX `/`）。
    pub relative_path: Option<String>,
    /// 音频本体快速指纹。
    pub audio_hash: Option<String>,
    /// 是否红心喜欢。
    pub is_favorite: bool,
    /// 半星评分（`0..=10`）。
    pub rating: u8,
}

/// Melo JSON 无损导出载荷结构。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeloJsonPlaylistPayload {
    /// 导出格式版本号（固定 `1`）。
    pub schema_version: u32,
    /// 歌单名。
    pub name: String,
    /// 歌单简介。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// 歌单类型（`static` / `folder` / `smart`）。
    pub kind: String,
    /// 导出时间（RFC3339）。
    pub exported_at: String,
    /// 曲目清单。
    pub songs: Vec<ExportSongRecord>,
}

/// 解析任意受支持格式的歌单文本。
///
/// # 参数
/// - `content`：歌单文本内容
/// - `explicit_format`：显式指定格式（`None` 时结合文件名与内容自动识别）
/// - `file_name`：可选原始文件名（用于扩展名辅助识别）
///
/// # 返回值
/// - `MeloResult<ParsedPlaylist>`：统一结构化的歌单解析结果
pub fn parse_playlist_content(
    content: &str,
    explicit_format: Option<PlaylistFileFormat>,
    file_name: Option<&str>,
) -> MeloResult<ParsedPlaylist> {
    let clean = content.trim_start_matches('\u{feff}');
    let format = explicit_format.unwrap_or_else(|| PlaylistFileFormat::detect(file_name, clean));
    match format {
        PlaylistFileFormat::M3u8 => Ok(parse_m3u8(clean)),
        PlaylistFileFormat::Json => parse_melo_json(clean),
        PlaylistFileFormat::Pls => Ok(parse_pls(clean)),
        PlaylistFileFormat::Xspf => Ok(parse_xspf(clean)),
        PlaylistFileFormat::Csv => Ok(parse_csv(clean)),
    }
}

/// 将歌单及曲目导出为指定格式的 UTF-8 文本。
///
/// # 参数
/// - `format`：目标格式（`m3u8` / `json` / `pls` / `xspf` / `csv`）
/// - `name`：歌单名
/// - `description`：歌单简介
/// - `kind`：歌单类型
/// - `songs`：曲目列表
/// - `path_mode`：导出路径策略（相对路径或绝对路径）
///
/// # 返回值
/// - `MeloResult<String>`：序列化后的歌单文件内容
pub fn export_playlist_content(
    format: PlaylistFileFormat,
    name: &str,
    description: Option<&str>,
    kind: &str,
    songs: &[ExportSongRecord],
    path_mode: ExportPathMode,
) -> MeloResult<String> {
    match format {
        PlaylistFileFormat::M3u8 => Ok(export_m3u8(name, songs, path_mode)),
        PlaylistFileFormat::Json => export_melo_json(name, description, kind, songs),
        PlaylistFileFormat::Pls => Ok(export_pls(songs, path_mode)),
        PlaylistFileFormat::Xspf => Ok(export_xspf(name, songs, path_mode)),
        PlaylistFileFormat::Csv => Ok(export_csv(songs)),
    }
}

fn select_export_path(song: &ExportSongRecord, mode: ExportPathMode) -> &str {
    match mode {
        ExportPathMode::Relative => song.relative_path.as_deref().unwrap_or(&song.path),
        ExportPathMode::Absolute => &song.path,
    }
}

/// 解析 `#EXTINF` / `TitleN` 中的 `"艺人 - 歌名"` 或纯 `"歌名"` 文本。
fn split_artist_title(label: &str) -> (Option<String>, Option<String>) {
    let trimmed = label.trim();
    if trimmed.is_empty() {
        return (None, None);
    }
    if let Some((left, right)) = trimmed.split_once(" - ") {
        let a = left.trim();
        let t = right.trim();
        if !a.is_empty() && !t.is_empty() {
            return (Some(a.to_string()), Some(t.to_string()));
        }
    }
    (None, Some(trimmed.to_string()))
}

fn parse_m3u8(content: &str) -> ParsedPlaylist {
    let mut name = None;
    let mut entries = Vec::new();
    let mut pending_duration: Option<f64> = None;
    let mut pending_artist: Option<String> = None;
    let mut pending_title: Option<String> = None;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#PLAYLIST:") {
            let trimmed = rest.trim();
            if !trimmed.is_empty() {
                name = Some(trimmed.to_string());
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXTINF:") {
            let (dur_part, label_part) = rest.split_once(',').unwrap_or((rest, ""));
            // 兼容 `#EXTINF:234 tvg-id="...",Artist - Title` 扩展属性写法
            let dur_token = dur_part.split_whitespace().next().unwrap_or("");
            pending_duration = dur_token.parse::<f64>().ok().filter(|d| *d > 0.0);
            let (artist, title) = split_artist_title(label_part);
            pending_artist = artist;
            pending_title = title;
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        entries.push(ParsedPlaylistEntry {
            raw_path: Some(line.to_string()),
            title: pending_title.take(),
            artist: pending_artist.take(),
            album: None,
            duration_seconds: pending_duration.take(),
            audio_hash: None,
        });
    }

    ParsedPlaylist {
        format: PlaylistFileFormat::M3u8,
        name,
        description: None,
        entries,
    }
}

fn export_m3u8(name: &str, songs: &[ExportSongRecord], path_mode: ExportPathMode) -> String {
    let mut out = String::new();
    out.push_str("#EXTM3U\n");
    out.push_str(&format!("#PLAYLIST:{name}\n"));
    for song in songs {
        let dur = song
            .duration_seconds
            .map(|d| d.round() as i64)
            .unwrap_or(-1);
        let label = match song.artist.as_deref().filter(|a| !a.is_empty()) {
            Some(artist) => format!("{artist} - {}", song.title),
            None => song.title.clone(),
        };
        out.push_str(&format!("#EXTINF:{dur},{label}\n"));
        out.push_str(select_export_path(song, path_mode));
        out.push('\n');
    }
    out
}

fn parse_melo_json(content: &str) -> MeloResult<ParsedPlaylist> {
    let value: serde_json::Value = serde_json::from_str(content)
        .map_err(|err| MeloError::Message(format!("invalid_playlist_json:{err}")))?;

    let (name, description, raw_items) = if let Some(arr) = value.as_array() {
        (None, None, arr.as_slice())
    } else if let Some(obj) = value.as_object() {
        let name = obj
            .get("name")
            .or_else(|| obj.get("title"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let description = obj
            .get("description")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let arr = obj
            .get("songs")
            .or_else(|| obj.get("tracks"))
            .or_else(|| obj.get("items"))
            .and_then(|v| v.as_array())
            .map(Vec::as_slice)
            .ok_or_else(|| {
                MeloError::Message("invalid_playlist_json:missing_songs_array".into())
            })?;
        (name, description, arr)
    } else {
        return Err(MeloError::Message(
            "invalid_playlist_json:expected_object_or_array".into(),
        ));
    };

    let mut entries = Vec::with_capacity(raw_items.len());
    for item in raw_items {
        if let Some(path_str) = item.as_str() {
            let trimmed = path_str.trim();
            if !trimmed.is_empty() {
                entries.push(ParsedPlaylistEntry {
                    raw_path: Some(trimmed.to_string()),
                    ..Default::default()
                });
            }
            continue;
        }
        let Some(obj) = item.as_object() else {
            continue;
        };
        let pick_str = |keys: &[&str]| -> Option<String> {
            for k in keys {
                if let Some(s) = obj.get(*k).and_then(|v| v.as_str()) {
                    let t = s.trim();
                    if !t.is_empty() {
                        return Some(t.to_string());
                    }
                }
            }
            None
        };
        entries.push(ParsedPlaylistEntry {
            raw_path: pick_str(&["relative_path", "path", "file", "location"]),
            title: pick_str(&["title", "name", "track"]),
            artist: pick_str(&["artist", "creator", "singer"]),
            album: pick_str(&["album"]),
            duration_seconds: obj
                .get("duration_seconds")
                .or_else(|| obj.get("duration"))
                .and_then(|v| v.as_f64()),
            audio_hash: pick_str(&["audio_hash"]),
        });
    }

    Ok(ParsedPlaylist {
        format: PlaylistFileFormat::Json,
        name,
        description,
        entries,
    })
}

fn export_melo_json(
    name: &str,
    description: Option<&str>,
    kind: &str,
    songs: &[ExportSongRecord],
) -> MeloResult<String> {
    let payload = MeloJsonPlaylistPayload {
        schema_version: 1,
        name: name.to_string(),
        description: description.map(str::to_string),
        kind: kind.to_string(),
        exported_at: crate::core::db::now_text(),
        songs: songs.to_vec(),
    };
    serde_json::to_string_pretty(&payload)
        .map_err(|err| MeloError::Message(format!("export_playlist_json_failed:{err}")))
}

fn parse_pls(content: &str) -> ParsedPlaylist {
    let mut files: std::collections::BTreeMap<usize, String> = std::collections::BTreeMap::new();
    let mut titles: std::collections::BTreeMap<usize, String> = std::collections::BTreeMap::new();
    let mut lengths: std::collections::BTreeMap<usize, f64> = std::collections::BTreeMap::new();

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty()
            || line.starts_with('[')
            || line.starts_with(';')
            || line.starts_with('#')
        {
            continue;
        }
        let Some((key_raw, val_raw)) = line.split_once('=') else {
            continue;
        };
        let key = key_raw.trim().to_ascii_lowercase();
        let val = val_raw.trim();
        if let Some(num) = key
            .strip_prefix("file")
            .and_then(|s| s.parse::<usize>().ok())
        {
            if !val.is_empty() {
                files.insert(num, val.to_string());
            }
        } else if let Some(num) = key
            .strip_prefix("title")
            .and_then(|s| s.parse::<usize>().ok())
        {
            if !val.is_empty() {
                titles.insert(num, val.to_string());
            }
        } else if let Some(num) = key
            .strip_prefix("length")
            .and_then(|s| s.parse::<usize>().ok())
            && let Ok(sec) = val.parse::<f64>()
            && sec > 0.0
        {
            lengths.insert(num, sec);
        }
    }

    let entries = files
        .into_iter()
        .map(|(idx, path)| {
            let (artist, title) = titles
                .get(&idx)
                .map(|t| split_artist_title(t))
                .unwrap_or((None, None));
            ParsedPlaylistEntry {
                raw_path: Some(path),
                title,
                artist,
                album: None,
                duration_seconds: lengths.get(&idx).copied(),
                audio_hash: None,
            }
        })
        .collect();

    ParsedPlaylist {
        format: PlaylistFileFormat::Pls,
        name: None,
        description: None,
        entries,
    }
}

fn export_pls(songs: &[ExportSongRecord], path_mode: ExportPathMode) -> String {
    let mut out = String::new();
    out.push_str("[playlist]\n");
    for (idx, song) in songs.iter().enumerate() {
        let n = idx + 1;
        out.push_str(&format!(
            "File{n}={}\n",
            select_export_path(song, path_mode)
        ));
        let label = match song.artist.as_deref().filter(|a| !a.is_empty()) {
            Some(artist) => format!("{artist} - {}", song.title),
            None => song.title.clone(),
        };
        out.push_str(&format!("Title{n}={label}\n"));
        let len = song
            .duration_seconds
            .map(|d| d.round() as i64)
            .unwrap_or(-1);
        out.push_str(&format!("Length{n}={len}\n"));
    }
    out.push_str(&format!("NumberOfEntries={}\nVersion=2\n", songs.len()));
    out
}

/// 提取简单 XML 标签内的文本内容（大小写不敏感、忽略标签属性）。
fn extract_xml_tag(xml: &str, tag: &str) -> Option<String> {
    let lower = xml.to_ascii_lowercase();
    let open_prefix = format!("<{}", tag.to_ascii_lowercase());
    let close_pat = format!("</{}>", tag.to_ascii_lowercase());

    let mut search_from = 0usize;
    while let Some(rel_start) = lower[search_from..].find(&open_prefix) {
        let abs_start = search_from + rel_start;
        let after_name = abs_start + open_prefix.len();
        let next_byte = lower.as_bytes().get(after_name).copied();
        if !matches!(next_byte, Some(b'>' | b' ' | b'\t' | b'\r' | b'\n' | b'/')) {
            search_from = after_name;
            continue;
        }
        let gt_rel = lower[after_name..].find('>')?;
        let gt_pos = after_name + gt_rel;
        if xml.as_bytes().get(gt_pos.saturating_sub(1)) == Some(&b'/') {
            return None;
        }
        let body_start = gt_pos + 1;
        let body_end = body_start + lower[body_start..].find(&close_pat)?;
        let raw = xml[body_start..body_end].trim();
        let unescaped = unescape_xml(raw);
        return if unescaped.is_empty() {
            None
        } else {
            Some(unescaped)
        };
    }
    None
}

fn unescape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';') {
            let entity = &after[..semi];
            match entity {
                "amp" => out.push('&'),
                "lt" => out.push('<'),
                "gt" => out.push('>'),
                "quot" => out.push('"'),
                "apos" => out.push('\''),
                _ if entity.starts_with('#') => {
                    let parsed = if let Some(hex) = entity
                        .strip_prefix("#x")
                        .or_else(|| entity.strip_prefix("#X"))
                    {
                        u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
                    } else {
                        entity[1..].parse::<u32>().ok().and_then(char::from_u32)
                    };
                    if let Some(ch) = parsed {
                        out.push(ch);
                    } else {
                        out.push('&');
                        out.push_str(entity);
                        out.push(';');
                    }
                }
                _ => {
                    out.push('&');
                    out.push_str(entity);
                    out.push(';');
                }
            }
            rest = &after[semi + 1..];
        } else {
            out.push_str(rest);
            return out;
        }
    }
    out.push_str(rest);
    out
}

fn escape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}

fn parse_xspf(content: &str) -> ParsedPlaylist {
    let lower = content.to_ascii_lowercase();
    let tracklist_pos = lower.find("<tracklist").unwrap_or(content.len());
    let name = extract_xml_tag(&content[..tracklist_pos], "title");

    let mut entries = Vec::new();
    let mut cursor = tracklist_pos;
    while let Some(rel_open) = lower[cursor..].find("<track") {
        let abs_open = cursor + rel_open;
        let after_tag = abs_open + "<track".len();
        if !matches!(
            lower.as_bytes().get(after_tag).copied(),
            Some(b'>' | b' ' | b'\t' | b'\r' | b'\n')
        ) {
            cursor = after_tag;
            continue;
        }
        let Some(rel_close) = lower[after_tag..].find("</track>") else {
            break;
        };
        let block_end = after_tag + rel_close;
        let block = &content[abs_open..block_end];
        let raw_path = extract_xml_tag(block, "location");
        let title = extract_xml_tag(block, "title");
        let artist = extract_xml_tag(block, "creator");
        let album = extract_xml_tag(block, "album");
        let duration_seconds = extract_xml_tag(block, "duration")
            .and_then(|d| d.parse::<f64>().ok())
            .filter(|ms| *ms > 0.0)
            .map(|ms| ms / 1000.0);

        if raw_path.is_some() || title.is_some() {
            entries.push(ParsedPlaylistEntry {
                raw_path,
                title,
                artist,
                album,
                duration_seconds,
                audio_hash: None,
            });
        }
        cursor = block_end + "</track>".len();
    }

    ParsedPlaylist {
        format: PlaylistFileFormat::Xspf,
        name,
        description: None,
        entries,
    }
}

fn export_xspf(name: &str, songs: &[ExportSongRecord], path_mode: ExportPathMode) -> String {
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str("<playlist version=\"1\" xmlns=\"http://xspf.org/ns/0/\">\n");
    out.push_str(&format!("  <title>{}</title>\n", escape_xml(name)));
    out.push_str("  <trackList>\n");
    for song in songs {
        out.push_str("    <track>\n");
        out.push_str(&format!(
            "      <location>{}</location>\n",
            escape_xml(select_export_path(song, path_mode))
        ));
        out.push_str(&format!(
            "      <title>{}</title>\n",
            escape_xml(&song.title)
        ));
        if let Some(artist) = song.artist.as_deref().filter(|a| !a.is_empty()) {
            out.push_str(&format!(
                "      <creator>{}</creator>\n",
                escape_xml(artist)
            ));
        }
        if let Some(album) = song.album.as_deref().filter(|a| !a.is_empty()) {
            out.push_str(&format!("      <album>{}</album>\n", escape_xml(album)));
        }
        if let Some(dur) = song.duration_seconds.filter(|d| *d > 0.0) {
            out.push_str(&format!(
                "      <duration>{}</duration>\n",
                (dur * 1000.0).round() as u64
            ));
        }
        out.push_str("    </track>\n");
    }
    out.push_str("  </trackList>\n</playlist>\n");
    out
}

/// 轻量 RFC 4180 CSV 解析器（支持双引号转义与带逗号/换行的字段）。
fn parse_csv_rows(content: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = content.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(ch);
            }
        } else {
            match ch {
                '"' if field.is_empty() => in_quotes = true,
                ',' => {
                    row.push(std::mem::take(&mut field));
                }
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    row.push(std::mem::take(&mut field));
                    if row.iter().any(|c| !c.trim().is_empty()) {
                        rows.push(std::mem::take(&mut row));
                    } else {
                        row.clear();
                    }
                }
                '\n' => {
                    row.push(std::mem::take(&mut field));
                    if row.iter().any(|c| !c.trim().is_empty()) {
                        rows.push(std::mem::take(&mut row));
                    } else {
                        row.clear();
                    }
                }
                other => field.push(other),
            }
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        if row.iter().any(|c| !c.trim().is_empty()) {
            rows.push(row);
        }
    }
    rows
}

fn parse_csv(content: &str) -> ParsedPlaylist {
    let rows = parse_csv_rows(content);
    if rows.is_empty() {
        return ParsedPlaylist {
            format: PlaylistFileFormat::Csv,
            name: None,
            description: None,
            entries: Vec::new(),
        };
    }

    let header_lower: Vec<String> = rows[0]
        .iter()
        .map(|h| h.trim().trim_start_matches('\u{feff}').to_ascii_lowercase())
        .collect();
    let find_col = |candidates: &[&str]| -> Option<usize> {
        header_lower
            .iter()
            .position(|h| candidates.iter().any(|c| h == c))
    };

    let col_title = find_col(&[
        "title",
        "track",
        "track name",
        "song",
        "song name",
        "name",
        "歌名",
        "标题",
        "歌曲",
        "曲名",
    ]);
    let col_artist = find_col(&[
        "artist",
        "artists",
        "artist name",
        "artist name(s)",
        "creator",
        "singer",
        "歌手",
        "艺人",
        "艺术家",
    ]);
    let col_album = find_col(&["album", "album name", "专辑"]);
    let col_path = find_col(&["relative_path", "path", "file", "location", "路径", "文件"]);
    let col_hash = find_col(&["audio_hash", "hash"]);
    let has_header = col_title.is_some() || col_artist.is_some() || col_path.is_some();

    let (title_idx, artist_idx, album_idx, path_idx, hash_idx, start_row) = if has_header {
        (col_title, col_artist, col_album, col_path, col_hash, 1usize)
    } else {
        // 无表头回退约定：`title, artist, album, path`
        (Some(0), Some(1), Some(2), Some(3), None, 0usize)
    };

    let mut entries = Vec::new();
    for row in rows.into_iter().skip(start_row) {
        let get = |idx: Option<usize>| -> Option<String> {
            idx.and_then(|i| row.get(i))
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        };
        let entry = ParsedPlaylistEntry {
            raw_path: get(path_idx),
            title: get(title_idx),
            artist: get(artist_idx),
            album: get(album_idx),
            duration_seconds: None,
            audio_hash: get(hash_idx),
        };
        if entry.raw_path.is_some() || entry.title.is_some() || entry.audio_hash.is_some() {
            entries.push(entry);
        }
    }

    ParsedPlaylist {
        format: PlaylistFileFormat::Csv,
        name: None,
        description: None,
        entries,
    }
}

fn escape_csv_cell(raw: &str) -> String {
    if raw.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", raw.replace('"', "\"\""))
    } else {
        raw.to_string()
    }
}

fn export_csv(songs: &[ExportSongRecord]) -> String {
    let mut out =
        String::from("\u{feff}title,artist,album,duration_seconds,relative_path,path,audio_hash\n");
    for song in songs {
        let cells = [
            escape_csv_cell(&song.title),
            escape_csv_cell(song.artist.as_deref().unwrap_or("")),
            escape_csv_cell(song.album.as_deref().unwrap_or("")),
            song.duration_seconds
                .map(|d| format!("{d:.1}"))
                .unwrap_or_default(),
            escape_csv_cell(song.relative_path.as_deref().unwrap_or("")),
            escape_csv_cell(&song.path),
            escape_csv_cell(song.audio_hash.as_deref().unwrap_or("")),
        ];
        out.push_str(&cells.join(","));
        out.push('\n');
    }
    out
}
