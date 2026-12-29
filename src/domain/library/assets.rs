use crate::core::config::settings::AssetSourcePriority;
use crate::core::error::{MeloError, MeloResult};
use crate::domain::library::metadata::{LyricsSourceKind, SongMetadata};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

/// 支持的旁置歌词扩展名（按逐字精度与时间轴丰富度从高到低排序）。
pub const SIDECAR_LYRICS_EXTENSIONS: [&str; 7] =
    ["ttml", "yrc", "qrc", "eslrc", "lrcx", "lrc", "txt"];

/// 支持的旁置封面图片扩展名（按优先级排序）。
pub const SIDECAR_COVER_EXTENSIONS: [&str; 4] = ["jpg", "jpeg", "png", "webp"];

/// 目录级通用封面文件名主干（大小写不敏感匹配）。
pub const SIDECAR_DIR_COVER_NAMES: [&str; 5] = ["cover", "folder", "front", "album", "art"];

/// 旁置封面的归属范围。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SidecarCoverScope {
    /// 单曲同名专属封面（如 `晴天.jpg`）。
    Track,
    /// 专辑/目录共享封面（如 `cover.jpg`、`Folder.PNG`）。
    Directory,
}

impl SidecarCoverScope {
    /// 返回稳定字符串标识。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `&'static str`：`"track"` 或 `"directory"`
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Track => "track",
            Self::Directory => "directory",
        }
    }
}

/// 命中旁置封面文件及其作用范围。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidecarCoverMatch {
    /// 封面文件路径。
    pub path: PathBuf,
    /// 封面作用范围（单曲同名或目录共享）。
    pub scope: SidecarCoverScope,
}

/// 解析完成后的歌词选择结果。
#[derive(Debug, Clone)]
pub struct ResolvedLyrics {
    /// 最终歌词文本。
    pub text: String,
    /// 来源类型。
    pub source_kind: LyricsSourceKind,
    /// 来源路径。
    pub source_path: Option<String>,
    /// 歌词格式（如 `ttml` / `yrc` / `qrc` / `eslrc` / `lrcx` / `lrc` / `txt` / `plain`）。
    pub format: String,
}

/// 列出目录中的普通文件条目（跳过符号链接与非文件项），返回 `(完整路径, 小写主干, 小写扩展名)`。
fn list_regular_dir_files(dir: &Path) -> Vec<(PathBuf, String, String, String)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if !ft.is_file() {
            continue;
        }
        let path = entry.path();
        if is_staging(&path) {
            continue;
        }
        let Some(ext) = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
        else {
            continue;
        };
        let Some(raw_stem) = path
            .file_stem()
            .and_then(|s| s.to_str())
            .map(str::to_string)
        else {
            continue;
        };
        let lower_stem = raw_stem.to_lowercase();
        out.push((path, raw_stem, lower_stem, ext));
    }
    out
}

/// 查找与音频文件同名的最优歌词 sidecar 路径（支持逐字格式与大小写不敏感匹配）。
///
/// # 参数
/// - `path`：音频文件路径
///
/// # 返回值
/// - `Option<(PathBuf, String)>`：命中路径与归一化小写扩展名
pub fn find_sidecar_lyrics_path(path: &Path) -> Option<(PathBuf, String)> {
    let dir = path.parent()?;
    let target_stem = path.file_stem()?.to_str()?;
    let target_stem_lower = target_stem.to_lowercase();
    let files = list_regular_dir_files(dir);

    for ext in SIDECAR_LYRICS_EXTENSIONS {
        // 先找大小写完全一致的主干，再回退大小写不敏感主干，保证确定性顺序
        let mut fallback: Option<PathBuf> = None;
        for (candidate, raw_stem, lower_stem, lower_ext) in &files {
            if lower_ext != ext {
                continue;
            }
            if raw_stem == target_stem {
                return Some((candidate.clone(), ext.to_string()));
            }
            if fallback.is_none() && lower_stem == &target_stem_lower {
                fallback = Some(candidate.clone());
            }
        }
        if let Some(found) = fallback {
            return Some((found, ext.to_string()));
        }
    }

    None
}

/// 查找与音频文件同名的歌词 sidecar（优先逐字格式 `.ttml/.yrc/.qrc/.eslrc/.lrcx`，其次 `.lrc/.txt`，大小写不敏感）。
///
/// # 参数
/// - `path`：音频文件路径
///
/// # 返回值
/// - `Option<(String, String, String)>`：依次为歌词路径、规范化歌词文本、歌词格式
pub fn find_sidecar_lyrics(path: &std::path::Path) -> Option<(String, String, String)> {
    for ext in SIDECAR_LYRICS_EXTENSIONS {
        if let Some(candidate) = find_sidecar_lyrics_with_extension(path, ext) {
            return Some(candidate);
        }
    }

    None
}

/// 根据扩展名查找歌词 sidecar（支持大小写不敏感匹配，自动去除 UTF-8 BOM）。
///
/// # 参数
/// - `path`：音频文件路径
/// - `extension`：歌词扩展名（如 `ttml` / `yrc` / `qrc` / `eslrc` / `lrcx` / `lrc` / `txt`）
///
/// # 返回值
/// - `Option<(String, String, String)>`：依次为歌词路径、规范化歌词文本、歌词格式
pub fn find_sidecar_lyrics_with_extension(
    path: &std::path::Path,
    extension: &str,
) -> Option<(String, String, String)> {
    let dir = path.parent()?;
    let target_stem = path.file_stem()?.to_string_lossy();
    let target_ext = extension
        .trim()
        .trim_start_matches('.')
        .to_ascii_lowercase();
    if target_ext.is_empty() {
        return None;
    }

    let exact = path.with_file_name(format!("{target_stem}.{target_ext}"));
    let candidate = if exact.symlink_metadata().is_ok_and(|m| m.is_file()) {
        exact
    } else {
        let target_stem_lower = target_stem.to_lowercase();
        let files = list_regular_dir_files(dir);
        let mut fallback: Option<PathBuf> = None;
        let mut exact_stem_hit: Option<PathBuf> = None;
        for (p, raw_stem, lower_stem, lower_ext) in files {
            if lower_ext != target_ext {
                continue;
            }
            if raw_stem == target_stem.as_ref() {
                exact_stem_hit = Some(p);
                break;
            }
            if fallback.is_none() && lower_stem == target_stem_lower {
                fallback = Some(p);
            }
        }
        exact_stem_hit.or(fallback)?
    };

    let raw = String::from_utf8(read_asset(&candidate, 4 * 1024 * 1024).ok()?).ok()?;
    // 保留原始时间轴与逐字标签（TTML/YRC/QRC/ESLRC/LRC），仅清理 BOM 与首尾空白。
    let lyrics = raw.trim_start_matches('\u{feff}').trim().to_string();
    if lyrics.is_empty() {
        return None;
    }

    Some((candidate.to_string_lossy().into_owned(), lyrics, target_ext))
}

/// 按默认优先级（Sidecar 优先于音频内嵌）解析歌词来源。
///
/// # 参数
/// - `path`：音频文件路径
/// - `metadata`：读取器返回的原始元数据
///
/// # 返回值
/// - `Option<ResolvedLyrics>`：最终选择的歌词结果
pub fn resolve_lyrics(path: &std::path::Path, metadata: &SongMetadata) -> Option<ResolvedLyrics> {
    resolve_lyrics_with_priority(path, metadata, AssetSourcePriority::SidecarFirst)
}

/// 按指定优先级策略（`SidecarFirst` 或 `EmbeddedFirst`）解析歌词来源。
///
/// # 参数
/// - `path`：音频文件路径
/// - `metadata`：读取器返回的原始元数据
/// - `priority`：资源优先级策略
///
/// # 返回值
/// - `Option<ResolvedLyrics>`：最终选择的歌词结果
pub fn resolve_lyrics_with_priority(
    path: &std::path::Path,
    metadata: &SongMetadata,
    priority: AssetSourcePriority,
) -> Option<ResolvedLyrics> {
    let pick_sidecar = || {
        find_sidecar_lyrics(path).map(|(source_path, text, format)| ResolvedLyrics {
            text,
            source_kind: LyricsSourceKind::Sidecar,
            source_path: Some(source_path),
            format,
        })
    };
    let pick_embedded = || {
        metadata
            .lyrics
            .as_deref()
            .map(|t| t.trim_start_matches('\u{feff}').trim())
            .filter(|t| !t.is_empty())
            .map(|text| ResolvedLyrics {
                text: text.to_string(),
                source_kind: metadata.lyrics_source_kind.clone(),
                source_path: None,
                format: metadata
                    .lyrics_format
                    .clone()
                    .unwrap_or_else(|| detect_lyrics_format(text, None)),
            })
    };

    match priority {
        AssetSourcePriority::SidecarFirst => pick_sidecar().or_else(pick_embedded),
        AssetSourcePriority::EmbeddedFirst => pick_embedded().or_else(pick_sidecar),
    }
}

/// 根据歌词文本内容或提示扩展名推断规范化的歌词格式扩展名。
///
/// # 参数
/// - `raw`：原始歌词文本
/// - `hint`：可选格式提示（如 `ttml`、`yrc`、`qrc`、`eslrc`、`lrcx`、`lrc`、`txt`）
///
/// # 返回值
/// - `String`：规范化小写扩展名（不含前导点）
pub fn detect_lyrics_format(raw: &str, hint: Option<&str>) -> String {
    if let Some(h) = hint
        .map(|s| s.trim().trim_start_matches('.').to_ascii_lowercase())
        .filter(|s| SIDECAR_LYRICS_EXTENSIONS.contains(&s.as_str()))
    {
        return h;
    }
    let trimmed = raw.trim_start_matches('\u{feff}').trim();
    if trimmed.contains("<tt") || trimmed.contains("<p begin=") {
        return "ttml".to_string();
    }
    if trimmed.lines().any(|line| {
        let l = line.trim();
        l.starts_with('[') && l.contains("](") && l.contains(',')
    }) {
        return "yrc".to_string();
    }
    if trimmed.contains("<00:") || trimmed.contains("<01:") || trimmed.contains("<02:") {
        return "eslrc".to_string();
    }
    if crate::domain::library::lyrics::has_lrc_timestamps(trimmed) {
        return "lrc".to_string();
    }
    "txt".to_string()
}

/// 在音频文件所在目录按两级规则查找封面 sidecar（大小写不敏感）：
/// 1. 优先匹配与单曲音频同名的 `<track_stem>.(jpg|jpeg|png|webp)`（`SidecarCoverScope::Track`）；
/// 2. 未命中时回退目录级 `(cover|folder|front|album|art).(jpg|jpeg|png|webp)`（`SidecarCoverScope::Directory`）。
///
/// # 参数
/// - `path`：音频文件路径
///
/// # 返回值
/// - `Option<SidecarCoverMatch>`：找到的封面路径及归属范围
pub fn find_cover_match(path: &std::path::Path) -> Option<SidecarCoverMatch> {
    let dir = path.parent()?;
    let files = list_regular_dir_files(dir);
    if files.is_empty() {
        return None;
    }

    // 1. 第一级：与音频主干同名的单曲专属封面
    if let Some(target_stem) = path.file_stem().and_then(|s| s.to_str()) {
        let target_stem_lower = target_stem.to_lowercase();
        for ext in SIDECAR_COVER_EXTENSIONS {
            let mut fallback: Option<PathBuf> = None;
            for (candidate, raw_stem, lower_stem, lower_ext) in &files {
                if lower_ext != ext {
                    continue;
                }
                if raw_stem == target_stem {
                    return Some(SidecarCoverMatch {
                        path: candidate.clone(),
                        scope: SidecarCoverScope::Track,
                    });
                }
                if fallback.is_none() && lower_stem == &target_stem_lower {
                    fallback = Some(candidate.clone());
                }
            }
            if let Some(found) = fallback {
                return Some(SidecarCoverMatch {
                    path: found,
                    scope: SidecarCoverScope::Track,
                });
            }
        }
    }

    // 2. 第二级：目录级共享封面（cover / folder / front / album / art）
    for name in SIDECAR_DIR_COVER_NAMES {
        for ext in SIDECAR_COVER_EXTENSIONS {
            let mut fallback: Option<PathBuf> = None;
            for (candidate, raw_stem, lower_stem, lower_ext) in &files {
                if lower_ext != ext {
                    continue;
                }
                if raw_stem == name {
                    return Some(SidecarCoverMatch {
                        path: candidate.clone(),
                        scope: SidecarCoverScope::Directory,
                    });
                }
                if fallback.is_none() && lower_stem == name {
                    fallback = Some(candidate.clone());
                }
            }
            if let Some(found) = fallback {
                return Some(SidecarCoverMatch {
                    path: found,
                    scope: SidecarCoverScope::Directory,
                });
            }
        }
    }

    None
}

/// 在音频文件所在目录查找封面 sidecar（单曲同名优先，目录级回退，大小写不敏感）。
///
/// # 参数
/// - `path`：音频文件路径
///
/// # 返回值
/// - `Option<PathBuf>`：找到的封面路径
pub fn find_cover(path: &std::path::Path) -> Option<std::path::PathBuf> {
    find_cover_match(path).map(|m| m.path)
}

/// 原子写入旁置文件或本地覆盖层文件（同目录临时文件 + `rename`，拒绝目录穿越与符号链接覆盖）。
///
/// # 参数
/// - `target`：目标文件路径
/// - `bytes`：待写入字节内容
///
/// # 返回值
/// - `MeloResult<()>`：写入结果
pub fn write_file_atomic(target: &Path, bytes: &[u8]) -> MeloResult<()> {
    if target.components().any(|c| c == Component::ParentDir) {
        return Err(MeloError::Message("unsafe_media_path".into()));
    }
    if target
        .symlink_metadata()
        .is_ok_and(|meta| meta.file_type().is_symlink())
    {
        return Err(MeloError::Message("unsafe_media_path".into()));
    }
    let parent = target
        .parent()
        .ok_or_else(|| MeloError::Message("invalid_target_parent".into()))?;
    std::fs::create_dir_all(parent).map_err(|err| MeloError::Message(err.to_string()))?;
    let stem = target
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("asset");
    let ext = target.extension().and_then(|e| e.to_str()).unwrap_or("tmp");
    let suffix = uuid::Uuid::new_v4().simple();
    let tmp_path = parent.join(format!(".{stem}.melo-tmp-{suffix}.{ext}"));

    let write_res = (|| -> MeloResult<()> {
        let mut file = std::fs::File::create_new(&tmp_path)
            .map_err(|err| MeloError::Message(format!("create_temp_failed: {err}")))?;
        file.write_all(bytes)
            .map_err(|err| MeloError::Message(format!("write_temp_failed: {err}")))?;
        file.sync_all()
            .map_err(|err| MeloError::Message(format!("sync_temp_failed: {err}")))?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }

    if let Err(err) = std::fs::rename(&tmp_path, target) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(MeloError::Message(format!("atomic_replace_failed: {err}")));
    }

    Ok(())
}

/// 将指定文件安全移入系统回收站（绝不直接永久删除）。
///
/// Linux 上优先调用 `gio trash`；无桌面会话时自动回退至 FreeDesktop 标准回收站
/// (`$XDG_DATA_HOME/Trash` 或 `~/.local/share/Trash`) 并写入 `.trashinfo` 还原元数据。
///
/// # 参数
/// - `path`：待移入回收站的普通文件路径
///
/// # 返回值
/// - `MeloResult<()>`：移入结果
pub fn move_file_to_trash(path: &Path) -> MeloResult<()> {
    let _ = safe_file(path)?;

    #[cfg(target_os = "linux")]
    {
        if let Ok(status) = std::process::Command::new("gio")
            .arg("trash")
            .arg("--")
            .arg(path)
            .status()
            && status.success()
        {
            return Ok(());
        }
        move_to_freedesktop_trash(path)
    }

    #[cfg(not(target_os = "linux"))]
    {
        move_to_freedesktop_trash(path)
    }
}

/// 回退至 FreeDesktop 回收站目录（`files/` + `info/*.trashinfo`），支持同盘原子 rename 与跨盘复制后清理。
fn move_to_freedesktop_trash(path: &Path) -> MeloResult<()> {
    let trash_root = std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(dirs::data_local_dir)
        .ok_or_else(|| MeloError::Message("trash_dir_unavailable".into()))?
        .join("Trash");
    let files_dir = trash_root.join("files");
    let info_dir = trash_root.join("info");
    std::fs::create_dir_all(&files_dir).map_err(|e| MeloError::Message(e.to_string()))?;
    std::fs::create_dir_all(&info_dir).map_err(|e| MeloError::Message(e.to_string()))?;

    let base_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("sidecar");
    let mut target_name = base_name.to_string();
    let mut dest_file = files_dir.join(&target_name);
    let mut dest_info = info_dir.join(format!("{target_name}.trashinfo"));
    if dest_file.exists() || dest_info.exists() {
        let suffix = uuid::Uuid::new_v4().simple();
        target_name = format!("{base_name}.{suffix}");
        dest_file = files_dir.join(&target_name);
        dest_info = info_dir.join(format!("{target_name}.trashinfo"));
    }

    let abs_path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let encoded_path = percent_encode_trash_path(&abs_path.to_string_lossy());
    let now = time::OffsetDateTime::now_utc();
    let deletion_date = format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        now.year(),
        u8::from(now.month()),
        now.day(),
        now.hour(),
        now.minute(),
        now.second()
    );
    let trashinfo = format!("[Trash Info]\nPath={encoded_path}\nDeletionDate={deletion_date}\n");
    std::fs::write(&dest_info, trashinfo).map_err(|e| MeloError::Message(e.to_string()))?;

    if std::fs::rename(path, &dest_file).is_err() {
        std::fs::copy(path, &dest_file).map_err(|e| {
            let _ = std::fs::remove_file(&dest_info);
            MeloError::Message(format!("trash_copy_failed: {e}"))
        })?;
        std::fs::remove_file(path).map_err(|e| {
            let _ = std::fs::remove_file(&dest_file);
            let _ = std::fs::remove_file(&dest_info);
            MeloError::Message(format!("trash_unlink_failed: {e}"))
        })?;
    }

    Ok(())
}

/// 按 FreeDesktop Trash 规范对路径字节做百分号编码（保留 `/` 与安全 ASCII 字符）。
fn percent_encode_trash_path(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            use std::fmt::Write as _;
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

/// 只读打开曲库普通文件。Unix 逐级相对已打开的目录解析，拒绝中间链接和末端链接。
pub fn safe_file(path: &Path) -> MeloResult<std::fs::File> {
    let denied = || MeloError::Message("unsafe_media_path".into());
    if path.components().any(|c| c == Component::ParentDir) {
        return Err(denied());
    }
    #[cfg(unix)]
    let file = {
        use rustix::fs::{Mode, OFlags, openat};
        let mut dir = std::fs::File::open(if path.is_absolute() { "/" } else { "." })
            .map_err(|_| denied())?;
        let mut parts = path
            .components()
            .filter_map(|c| match c {
                Component::Normal(part) => Some(part),
                _ => None,
            })
            .peekable();
        while let Some(part) = parts.next() {
            let mut flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
            if parts.peek().is_some() {
                flags |= OFlags::DIRECTORY;
            }
            dir = openat(&dir, part, flags, Mode::empty())
                .map_err(|_| denied())?
                .into();
        }
        dir
    };
    #[cfg(not(unix))]
    let file = {
        for part in path.ancestors().filter(|p| !p.as_os_str().is_empty()) {
            if part.symlink_metadata().map_err(|_| denied())?.is_symlink() {
                return Err(denied());
            }
        }
        std::fs::File::open(path).map_err(|_| denied())?
    };
    if !file.metadata().map_err(|_| denied())?.is_file() {
        return Err(denied());
    }
    Ok(file)
}

/// 在已验证的句柄上限量读取附属资源，防止读取期间文件增长。
pub fn read_asset(path: &Path, limit: u64) -> MeloResult<Vec<u8>> {
    let mut bytes = Vec::new();
    safe_file(path)?
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|err| MeloError::Message(err.to_string()))?;
    if bytes.len() as u64 > limit {
        return Err(MeloError::Message("asset_too_large".into()));
    }
    Ok(bytes)
}

/// 跳过未完成的原子写回和插件导入，避免临时文件进入索引。
pub(crate) fn is_staging(path: &Path) -> bool {
    path.file_name().and_then(|s| s.to_str()).is_some_and(|s| {
        s.starts_with('.')
            && (s.starts_with(".melo-import-")
                || s.contains(".melo-tmp-")
                || s.contains(".import."))
    })
}

#[cfg(test)]
mod tests;
