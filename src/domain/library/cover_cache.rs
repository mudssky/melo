use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use sha1::{Digest, Sha1};

use crate::core::config::paths;
use crate::core::config::settings::Settings;
use crate::core::error::{MeloError, MeloResult};

/// 缩略图最长边像素。
const THUMB_MAX_EDGE: u32 = 256;

/// 写入缓存后的封面定位信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredCover {
    /// 内容 SHA1 十六进制摘要。
    pub hash: String,
    /// 相对缓存目录的文件名，例如 `abc.jpg`。
    pub relative_path: String,
    /// 推断 MIME。
    pub mime: String,
}

/// 封面缓存目录统计。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CoverCacheStats {
    /// 缓存目录绝对路径。
    pub dir: String,
    /// 文件数量（含缩略图）。
    pub file_count: u64,
    /// 占用字节总数。
    pub total_bytes: u64,
    /// 配置的上限字节数。
    pub max_bytes: u64,
}

/// 解析后的封面字节载荷。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverBytes {
    /// 图片字节。
    pub bytes: Vec<u8>,
    /// MIME 类型。
    pub mime: String,
    /// 内容 SHA1（若已知）。
    pub hash: Option<String>,
}

/// 封面文件缓存：`<data>/covers/<sha1>.{ext}` + 按需缩略图。
#[derive(Debug, Clone)]
pub struct CoverCache {
    /// 缓存根目录。
    root: PathBuf,
    /// 体积上限。
    max_bytes: u64,
}

impl CoverCache {
    /// 直接指定根目录与上限（测试/工具用）。
    ///
    /// # 参数
    /// - `root`：缓存根目录
    /// - `max_bytes`：体积上限
    ///
    /// # 返回值
    /// - `Self`：缓存对象
    pub fn new(root: PathBuf, max_bytes: u64) -> Self {
        Self { root, max_bytes }
    }

    /// 根据配置构造封面缓存。
    ///
    /// # 参数
    /// - `settings`：全局配置
    ///
    /// # 返回值
    /// - `Self`：缓存对象
    pub fn from_settings(settings: &Settings) -> Self {
        let root = settings
            .library
            .covers
            .path
            .as_ref()
            .map(|path| path.as_std_path().to_path_buf())
            .unwrap_or_else(|| paths::default_covers_dir(settings.database.path.as_std_path()));
        Self {
            root,
            max_bytes: settings.library.covers.max_bytes,
        }
    }

    /// 返回缓存根目录。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `&Path`：缓存根
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// 确保缓存目录存在。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<()>`：创建结果
    pub fn ensure_dir(&self) -> MeloResult<()> {
        fs::create_dir_all(&self.root).map_err(|err| MeloError::Message(err.to_string()))
    }

    /// 将原始封面字节写入缓存（内容寻址，已存在则复用）。
    ///
    /// # 参数
    /// - `bytes`：图片字节
    /// - `mime_hint`：可选 MIME 提示
    ///
    /// # 返回值
    /// - `MeloResult<StoredCover>`：写入后的定位信息
    pub fn store_bytes(&self, bytes: &[u8], mime_hint: Option<&str>) -> MeloResult<StoredCover> {
        if bytes.is_empty() {
            return Err(MeloError::Message("cover_bytes_empty".to_string()));
        }
        self.ensure_dir()?;

        let hash = sha1_hex(bytes);
        let mime = normalize_mime(mime_hint.or_else(|| sniff_mime(bytes)));
        let ext = extension_for_mime(&mime);
        let relative_path = format!("{hash}.{ext}");
        let abs_path = self.root.join(&relative_path);

        if !abs_path.exists() {
            fs::write(&abs_path, bytes).map_err(|err| MeloError::Message(err.to_string()))?;
            // 新写入后按 mtime LRU 回收，避免无限膨胀。
            self.enforce_limit()?;
        }

        Ok(StoredCover {
            hash,
            relative_path,
            mime,
        })
    }

    /// 解析绝对路径。
    ///
    /// # 参数
    /// - `relative_path`：相对缓存目录的文件名
    ///
    /// # 返回值
    /// - `PathBuf`：绝对路径
    pub fn absolute_path(&self, relative_path: &str) -> PathBuf {
        self.root.join(relative_path)
    }

    /// 读取完整尺寸封面字节。
    ///
    /// # 参数
    /// - `relative_path`：缓存相对路径
    /// - `mime_hint`：可选 MIME
    ///
    /// # 返回值
    /// - `MeloResult<CoverBytes>`：完整图
    pub fn read_full(
        &self,
        relative_path: &str,
        mime_hint: Option<&str>,
    ) -> MeloResult<CoverBytes> {
        let abs = self.absolute_path(relative_path);
        let bytes = fs::read(&abs).map_err(|err| MeloError::Message(err.to_string()))?;
        let mime = normalize_mime(
            mime_hint
                .or_else(|| sniff_mime(&bytes))
                .or_else(|| mime_from_extension(Path::new(relative_path))),
        );
        let hash = Path::new(relative_path)
            .file_stem()
            .and_then(|stem| stem.to_str())
            .map(str::to_string);
        Ok(CoverBytes { bytes, mime, hash })
    }

    /// 确保缩略图存在并读取其字节。
    ///
    /// # 参数
    /// - `hash`：原图 SHA1
    /// - `full_relative_path`：完整图相对路径
    ///
    /// # 返回值
    /// - `MeloResult<CoverBytes>`：缩略图字节（webp）
    pub fn read_or_create_thumb(
        &self,
        hash: &str,
        full_relative_path: &str,
    ) -> MeloResult<CoverBytes> {
        let thumb_name = format!("{hash}_thumb.webp");
        let thumb_path = self.root.join(&thumb_name);
        if !thumb_path.exists() {
            let full = self.read_full(full_relative_path, None)?;
            let thumb_bytes = generate_thumb_webp(&full.bytes)?;
            self.ensure_dir()?;
            fs::write(&thumb_path, &thumb_bytes)
                .map_err(|err| MeloError::Message(err.to_string()))?;
            self.enforce_limit()?;
            return Ok(CoverBytes {
                bytes: thumb_bytes,
                mime: "image/webp".to_string(),
                hash: Some(hash.to_string()),
            });
        }

        let bytes = fs::read(&thumb_path).map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(CoverBytes {
            bytes,
            mime: "image/webp".to_string(),
            hash: Some(hash.to_string()),
        })
    }

    /// 统计缓存目录占用。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `CoverCacheStats`：统计结果
    pub fn stats(&self) -> CoverCacheStats {
        let mut file_count = 0u64;
        let mut total_bytes = 0u64;
        if let Ok(entries) = fs::read_dir(&self.root) {
            for entry in entries.flatten() {
                if let Ok(metadata) = entry.metadata()
                    && metadata.is_file()
                {
                    file_count += 1;
                    total_bytes = total_bytes.saturating_add(metadata.len());
                }
            }
        }
        CoverCacheStats {
            dir: self.root.display().to_string(),
            file_count,
            total_bytes,
            max_bytes: self.max_bytes,
        }
    }

    /// 超限时按 mtime 升序删除最旧文件，直到低于上限。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<u64>`：删除的文件数
    pub fn enforce_limit(&self) -> MeloResult<u64> {
        if self.max_bytes == 0 {
            return Ok(0);
        }

        let mut files = list_cache_files(&self.root)?;
        let mut total: u64 = files.iter().map(|file| file.size).sum();
        if total <= self.max_bytes {
            return Ok(0);
        }

        files.sort_by_key(|file| file.modified);
        let mut removed = 0u64;
        for file in files {
            if total <= self.max_bytes {
                break;
            }
            if fs::remove_file(&file.path).is_ok() {
                total = total.saturating_sub(file.size);
                removed += 1;
            }
        }
        Ok(removed)
    }

    /// 删除不在 live_hashes 集合中的缓存文件（含缩略图）。
    ///
    /// # 参数
    /// - `live_hashes`：仍被 DB 引用的 hash 列表
    ///
    /// # 返回值
    /// - `MeloResult<u64>`：删除文件数
    pub fn cleanup_orphans(&self, live_hashes: &[String]) -> MeloResult<u64> {
        if !self.root.exists() {
            return Ok(0);
        }
        let live: std::collections::HashSet<&str> =
            live_hashes.iter().map(String::as_str).collect();
        let mut removed = 0u64;
        for entry in fs::read_dir(&self.root).map_err(|err| MeloError::Message(err.to_string()))? {
            let entry = entry.map_err(|err| MeloError::Message(err.to_string()))?;
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let stem = name
                .strip_suffix("_thumb.webp")
                .or_else(|| Path::new(name).file_stem().and_then(|stem| stem.to_str()))
                .unwrap_or(name);
            if live.contains(stem) {
                continue;
            }
            if fs::remove_file(&path).is_ok() {
                removed += 1;
            }
        }
        Ok(removed)
    }
}

/// 缓存目录内的文件元信息。
struct CacheFile {
    path: PathBuf,
    size: u64,
    modified: SystemTime,
}

/// 列出缓存目录下的普通文件。
///
/// # 参数
/// - `root`：缓存根
///
/// # 返回值
/// - `MeloResult<Vec<CacheFile>>`：文件列表
fn list_cache_files(root: &Path) -> MeloResult<Vec<CacheFile>> {
    if !root.exists() {
        return Ok(Vec::new());
    }
    let mut files = Vec::new();
    for entry in fs::read_dir(root).map_err(|err| MeloError::Message(err.to_string()))? {
        let entry = entry.map_err(|err| MeloError::Message(err.to_string()))?;
        let path = entry.path();
        let metadata = entry
            .metadata()
            .map_err(|err| MeloError::Message(err.to_string()))?;
        if !metadata.is_file() {
            continue;
        }
        files.push(CacheFile {
            path,
            size: metadata.len(),
            modified: metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH),
        });
    }
    Ok(files)
}

/// 计算字节的 SHA1 十六进制摘要。
///
/// # 参数
/// - `bytes`：输入字节
///
/// # 返回值
/// - `String`：小写 hex
pub fn sha1_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha1::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// 规范化 MIME 字符串。
///
/// # 参数
/// - `mime`：可选 MIME
///
/// # 返回值
/// - `String`：规范化后的 MIME
fn normalize_mime(mime: Option<&str>) -> String {
    match mime.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => value.to_ascii_lowercase(),
        None => "application/octet-stream".to_string(),
    }
}

/// 根据 MIME 选择文件扩展名。
///
/// # 参数
/// - `mime`：MIME 类型
///
/// # 返回值
/// - `&'static str`：扩展名（无点）
fn extension_for_mime(mime: &str) -> &'static str {
    match mime {
        "image/jpeg" | "image/jpg" => "jpg",
        "image/png" => "png",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "image/bmp" => "bmp",
        _ => "bin",
    }
}

/// 根据扩展名猜测 MIME。
///
/// # 参数
/// - `path`：文件路径
///
/// # 返回值
/// - `Option<&'static str>`：MIME
fn mime_from_extension(path: &Path) -> Option<&'static str> {
    match path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .as_deref()
    {
        Some("jpg") | Some("jpeg") => Some("image/jpeg"),
        Some("png") => Some("image/png"),
        Some("webp") => Some("image/webp"),
        Some("gif") => Some("image/gif"),
        Some("bmp") => Some("image/bmp"),
        _ => None,
    }
}

/// 通过魔数嗅探常见图片 MIME。
///
/// # 参数
/// - `bytes`：文件头
///
/// # 返回值
/// - `Option<&'static str>`：MIME
fn sniff_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("image/jpeg");
    }
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n']) {
        return Some("image/png");
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some("image/gif");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    if bytes.starts_with(b"BM") {
        return Some("image/bmp");
    }
    None
}

/// 生成 webp 缩略图字节。
///
/// # 参数
/// - `bytes`：原图字节
///
/// # 返回值
/// - `MeloResult<Vec<u8>>`：webp 缩略图
fn generate_thumb_webp(bytes: &[u8]) -> MeloResult<Vec<u8>> {
    let image = image::load_from_memory(bytes)
        .map_err(|err| MeloError::Message(format!("cover_decode_failed:{err}")))?;
    let thumb = image.thumbnail(THUMB_MAX_EDGE, THUMB_MAX_EDGE);
    let mut out = std::io::Cursor::new(Vec::new());
    thumb
        .write_to(&mut out, image::ImageFormat::WebP)
        .map_err(|err| MeloError::Message(format!("cover_thumb_encode_failed:{err}")))?;
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests;
