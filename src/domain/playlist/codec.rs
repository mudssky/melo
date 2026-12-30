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

fn parse_xspf(content: &str) -> ParsedPlaylist {
    use quick_xml::Reader;
    use quick_xml::events::Event;

    let mut reader = Reader::from_str(content);
    let mut name: Option<String> = None;
    let mut entries = Vec::new();
    let mut in_track_list = false;
    let mut in_track = false;
    let mut active_tag: Option<String> = None;
    let mut text_buf = String::new();
    let mut current_entry: Option<ParsedPlaylistEntry> = None;

    let commit_field = |tag: &str,
                        raw_text: &str,
                        in_track_list: bool,
                        in_track: bool,
                        name: &mut Option<String>,
                        current_entry: &mut Option<ParsedPlaylistEntry>| {
        let value = raw_text.trim();
        if value.is_empty() {
            return;
        }
        if !in_track_list && tag == "title" && name.is_none() {
            *name = Some(value.to_string());
        } else if in_track && let Some(entry) = current_entry.as_mut() {
            match tag {
                "location" if entry.raw_path.is_none() => entry.raw_path = Some(value.to_string()),
                "title" if entry.title.is_none() => entry.title = Some(value.to_string()),
                "creator" if entry.artist.is_none() => entry.artist = Some(value.to_string()),
                "album" if entry.album.is_none() => entry.album = Some(value.to_string()),
                "duration" if entry.duration_seconds.is_none() => {
                    entry.duration_seconds = value
                        .parse::<f64>()
                        .ok()
                        .filter(|ms| *ms > 0.0)
                        .map(|ms| ms / 1000.0);
                }
                _ => {}
            }
        }
    };

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let tag = e.local_name().as_ref().to_ascii_lowercase();
                if tag == "tracklist" {
                    in_track_list = true;
                } else if in_track_list && tag == "track" {
                    in_track = true;
                    current_entry = Some(ParsedPlaylistEntry {
                        raw_path: None,
                        title: None,
                        artist: None,
                        album: None,
                        duration_seconds: None,
                        audio_hash: None,
                    });
                } else if (!in_track_list && tag == "title")
                    || (in_track
                        && matches!(
                            tag.as_str(),
                            "location" | "title" | "creator" | "album" | "duration"
                        ))
                {
                    text_buf.clear();
                    active_tag = Some(tag);
                }
            }
            Ok(Event::Empty(_)) => {
                // 自闭合空标签（如 `<title/>`）直接忽略，不影响后续同类标签解析
            }
            Ok(Event::Text(e)) => {
                if active_tag.is_some() {
                    text_buf.push_str(e.as_ref());
                }
            }
            Ok(Event::GeneralRef(e)) => {
                if active_tag.is_some() {
                    if let Ok(Some(ch)) = e.resolve_char_ref() {
                        text_buf.push(ch);
                    } else {
                        let raw = e.as_ref();
                        match quick_xml::escape::resolve_xml_entity(raw) {
                            Some(resolved) => text_buf.push_str(resolved),
                            None => {
                                text_buf.push('&');
                                text_buf.push_str(raw);
                                text_buf.push(';');
                            }
                        }
                    }
                }
            }
            Ok(Event::CData(e)) => {
                if active_tag.is_some() {
                    text_buf.push_str(e.as_ref());
                }
            }
            Ok(Event::End(e)) => {
                let tag = e.local_name().as_ref().to_ascii_lowercase();
                if active_tag.as_deref() == Some(tag.as_str()) {
                    commit_field(
                        &tag,
                        &text_buf,
                        in_track_list,
                        in_track,
                        &mut name,
                        &mut current_entry,
                    );
                    text_buf.clear();
                    active_tag = None;
                } else if tag == "track" && in_track {
                    in_track = false;
                    if let Some(entry) = current_entry.take()
                        && (entry.raw_path.is_some() || entry.title.is_some())
                    {
                        entries.push(entry);
                    }
                } else if tag == "tracklist" {
                    in_track_list = false;
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    ParsedPlaylist {
        format: PlaylistFileFormat::Xspf,
        name,
        description: None,
        entries,
    }
}

fn export_xspf(name: &str, songs: &[ExportSongRecord], path_mode: ExportPathMode) -> String {
    use quick_xml::escape::escape;

    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str("<playlist version=\"1\" xmlns=\"http://xspf.org/ns/0/\">\n");
    out.push_str(&format!("  <title>{}</title>\n", escape(name)));
    out.push_str("  <trackList>\n");
    for song in songs {
        out.push_str("    <track>\n");
        out.push_str(&format!(
            "      <location>{}</location>\n",
            escape(select_export_path(song, path_mode))
        ));
        out.push_str(&format!("      <title>{}</title>\n", escape(&song.title)));
        if let Some(artist) = song.artist.as_deref().filter(|a| !a.is_empty()) {
            out.push_str(&format!("      <creator>{}</creator>\n", escape(artist)));
        }
        if let Some(album) = song.album.as_deref().filter(|a| !a.is_empty()) {
            out.push_str(&format!("      <album>{}</album>\n", escape(album)));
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

/// 借助标准 `csv` crate 按 RFC 4180 解析 CSV 行（兼容变长列、双引号转义与带逗号/换行字段）。
fn parse_csv_rows(content: &str) -> Vec<Vec<String>> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .from_reader(content.as_bytes());
    let mut rows = Vec::new();
    for record in reader.records().flatten() {
        let cells: Vec<String> = record.iter().map(str::to_string).collect();
        if cells.iter().any(|c| !c.trim().is_empty()) {
            rows.push(cells);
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

fn export_csv(songs: &[ExportSongRecord]) -> String {
    let mut writer = csv::WriterBuilder::new().from_writer(Vec::new());
    let _ = writer.write_record([
        "title",
        "artist",
        "album",
        "duration_seconds",
        "relative_path",
        "path",
        "audio_hash",
    ]);
    for song in songs {
        let duration = song
            .duration_seconds
            .map(|d| format!("{d:.1}"))
            .unwrap_or_default();
        let _ = writer.write_record([
            song.title.as_str(),
            song.artist.as_deref().unwrap_or(""),
            song.album.as_deref().unwrap_or(""),
            duration.as_str(),
            song.relative_path.as_deref().unwrap_or(""),
            song.path.as_str(),
            song.audio_hash.as_deref().unwrap_or(""),
        ]);
    }
    let body = writer
        .into_inner()
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .unwrap_or_default();
    format!("\u{feff}{body}")
}
