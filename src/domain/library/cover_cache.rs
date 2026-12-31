use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::sync::{LazyLock, Mutex};

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use sha1::{Digest, Sha1};

use crate::core::config::paths;
use crate::core::config::settings::Settings;
use crate::core::error::{MeloError, MeloResult};
use crate::domain::library::assets::read_asset;

/// 缩略图最长边像素。
const THUMB_MAX_EDGE: u32 = 256;
const MAX_COVER_BYTES: u64 = 16 * 1024 * 1024;
const MARKER: &str = ".melo-cover-cache-v1";
static USAGE: LazyLock<Mutex<HashMap<PathBuf, u64>>> = LazyLock::new(Mutex::default);

fn cache_error(err: std::io::Error) -> MeloError {
    MeloError::Message(err.to_string())
}

// 目录下可能混有用户文件；只处理本程序生成的完整内容地址和缩略图名称。
fn cache_hash(name: &str) -> Option<&str> {
    let stem = name.strip_suffix("_thumb.webp").or_else(|| {
        let (stem, ext) = name.rsplit_once('.')?;
        matches!(ext, "jpg" | "png" | "webp" | "gif" | "bmp" | "bin").then_some(stem)
    })?;
    (stem.len() == 40
        && stem
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()))
    .then_some(stem)
}

/// 写入缓存后的封面定位信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredCover {
    /// 内容 SHA1 十六进制摘要。
    pub hash: String,
    /// 相对缓存目录的文件名，例如 `abc.jpg`。
    pub relative_path: String,
    /// 推断 MIME。
    pub mime: String,
    /// 原始封面字节大小。
    pub byte_size: u64,
    /// 封面像素宽度（若图片头可解析）。
    pub width: Option<u32>,
    /// 封面像素高度（若图片头可解析）。
    pub height: Option<u32>,
}

/// 仅解析图片文件头以获取像素尺寸（不做完整像素解码，适用于批量扫描与元数据回填）。
///
/// # 参数
/// - `bytes`：图片原始字节
///
/// # 返回值
/// - `(Option<u32>, Option<u32>)`：`(width, height)`；非受支持图片或头部损坏返回 `(None, None)`
pub fn probe_image_dimensions(bytes: &[u8]) -> (Option<u32>, Option<u32>) {
    image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()
        .and_then(|reader| reader.into_dimensions().ok())
        .map_or((None, None), |(w, h)| (Some(w), Some(h)))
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
    writable: bool,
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
        Self {
            root,
            max_bytes,
            writable: true,
        }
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
            // 自定义路径可能与其他资源共用，不能直接接管整个目录。
            .map(|path| path.as_std_path().join("melo-covers-v1"))
            .unwrap_or_else(|| paths::default_covers_dir(settings.database.path.as_std_path()));
        Self {
            root,
            max_bytes: settings.library.covers.max_bytes,
            writable: true,
        }
    }

    /// 路径落在只读保护区时仍可生成缩略图，但不落盘。
    pub(crate) fn disable_writes(&mut self) {
        self.writable = false;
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
        self.validate_root()?;
        fs::create_dir_all(&self.root).map_err(cache_error)?;
        let marker = self.root.join(MARKER);
        match fs::File::create_new(&marker) {
            Ok(_) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && self.owned() => Ok(()),
            Err(e) => Err(cache_error(e)),
        }
    }

    fn validate_root(&self) -> MeloResult<()> {
        if self
            .root
            .components()
            .any(|c| c == std::path::Component::ParentDir)
        {
            return Err(MeloError::Message("unsafe_cover_root".into()));
        }
        for parent in self
            .root
            .ancestors()
            .filter(|path| !path.as_os_str().is_empty())
        {
            match parent.symlink_metadata() {
                Ok(metadata) if metadata.is_dir() => (),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                _ => return Err(MeloError::Message("unsafe_cover_root".into())),
            }
        }
        Ok(())
    }

    fn owned(&self) -> bool {
        self.writable
            && self.validate_root().is_ok()
            && self
                .root
                .join(MARKER)
                .symlink_metadata()
                .is_ok_and(|meta| meta.is_file())
    }

    fn persist(&self, name: &str, bytes: &[u8]) -> MeloResult<()> {
        if cache_hash(name).is_none() || bytes.len() as u64 > MAX_COVER_BYTES {
            return Err(MeloError::Message("invalid_cover_cache_entry".into()));
        }
        if !self.writable {
            return Ok(());
        }
        let dest = self.root.join(name);
        if dest.symlink_metadata().is_ok_and(|meta| meta.is_file()) {
            return Ok(());
        }
        self.ensure_dir()?;
        let mut tmp = tempfile::NamedTempFile::new_in(&self.root).map_err(cache_error)?;
        tmp.write_all(bytes).map_err(cache_error)?;
        if let Err(err) = tmp.persist_noclobber(&dest) {
            if err.error.kind() == std::io::ErrorKind::AlreadyExists
                && dest.symlink_metadata().is_ok_and(|meta| meta.is_file())
            {
                return Ok(());
            }
            return Err(cache_error(err.error));
        }
        // 冷启动或确实可能超限时才重扫；回收到 90% 后再累加，避免每写入一张都遍历全目录。
        if self.max_bytes != 0 {
            let rescan = {
                let mut usage = USAGE.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(size) = usage.get_mut(&self.root) {
                    *size = size.saturating_add(bytes.len() as u64);
                    *size > self.max_bytes
                } else {
                    true
                }
            };
            if rescan {
                self.enforce_limit()?;
            }
        }
        Ok(())
    }

    /// 将原始封面字节写入缓存（内容寻址，已存在则复用）。
    ///
    /// # 参数
    /// - `bytes`：图片字节
    /// - `mime_hint`：可选 MIME 提示
    ///
    /// # 返回值
    /// - `MeloResult<StoredCover>`：写入后的定位信息
    pub fn store_bytes(&self, bytes: &[u8], _mime_hint: Option<&str>) -> MeloResult<StoredCover> {
        if bytes.is_empty() {
            return Err(MeloError::Message("cover_bytes_empty".to_string()));
        }
        let hash = sha1_hex(bytes);
        // 不可信音频可以声明任意 MIME。未知格式只记录为二进制，绝不作为活动文档返回。
        let mime = sniff_mime(bytes)
            .unwrap_or("application/octet-stream")
            .to_owned();
        let ext = extension_for_mime(&mime);
        let relative_path = format!("{hash}.{ext}");
        self.persist(&relative_path, bytes)?;
        let (width, height) = probe_image_dimensions(bytes);
        Ok(StoredCover {
            hash,
            relative_path,
            mime,
            byte_size: bytes.len() as u64,
            width,
            height,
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
        _mime_hint: Option<&str>,
    ) -> MeloResult<CoverBytes> {
        let hash = cache_hash(relative_path)
            .ok_or_else(|| MeloError::Message("invalid_cover_cache_path".into()))?;
        let bytes = read_asset(&self.absolute_path(relative_path), MAX_COVER_BYTES)?;
        if sha1_hex(&bytes) != hash {
            return Err(MeloError::Message("cover_cache_hash_mismatch".into()));
        }
        let mime = sniff_mime(&bytes)
            .unwrap_or("application/octet-stream")
            .to_owned();
        let hash = Some(hash.to_owned());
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
        if cache_hash(full_relative_path) != Some(hash) {
            return Err(MeloError::Message("invalid_cover_cache_hash".into()));
        }
        let thumb_name = format!("{hash}_thumb.webp");
        let thumb_path = self.root.join(&thumb_name);
        if !thumb_path.exists() {
            let full = self.read_full(full_relative_path, None)?;
            return self.thumb_from_bytes(hash, &full.bytes);
        }

        let bytes = read_asset(&thumb_path, MAX_COVER_BYTES)?;
        if sniff_mime(&bytes) != Some("image/webp") {
            return Err(MeloError::Message("invalid_thumb_format".into()));
        }
        Ok(CoverBytes {
            bytes,
            mime: "image/webp".to_string(),
            hash: Some(hash.to_string()),
        })
    }

    /// 在缓存被淘汰或禁止落盘时，直接从内存中的原图生成缩略图。
    pub(crate) fn thumb_from_bytes(&self, hash: &str, source: &[u8]) -> MeloResult<CoverBytes> {
        let bytes = generate_thumb_webp(source)?;
        self.persist(&format!("{hash}_thumb.webp"), &bytes)?;
        Ok(CoverBytes {
            bytes,
            mime: "image/webp".to_owned(),
            hash: Some(hash.to_owned()),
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
                if entry.file_name().to_str().and_then(cache_hash).is_some()
                    && let Ok(metadata) = entry.metadata()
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
        if self.max_bytes == 0 || !self.owned() {
            return Ok(0);
        }
        let mut usage = USAGE.lock().unwrap_or_else(|e| e.into_inner());
        let mut files = list_cache_files(&self.root)?;
        let mut total: u64 = files.iter().map(|file| file.size).sum();
        let mut removed = 0u64;
        if total > self.max_bytes {
            files.sort_by_key(|file| file.modified);
            for file in files {
                if total <= self.max_bytes - self.max_bytes / 10 {
                    break;
                }
                if file.remove_if_owned() {
                    total = total.saturating_sub(file.size);
                    removed += 1;
                }
            }
        }
        if usage.len() >= 32 {
            usage.clear();
        }
        usage.insert(self.root.clone(), total);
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
        if !self.owned() {
            return Ok(0);
        }
        let live: std::collections::HashSet<&str> =
            live_hashes.iter().map(String::as_str).collect();
        let mut removed = 0u64;
        for file in list_cache_files(&self.root)? {
            if let Some(hash) = file
                .path
                .file_name()
                .and_then(|name| name.to_str())
                .and_then(cache_hash)
                && !live.contains(hash)
                && file.remove_if_owned()
            {
                removed += 1;
            }
        }
        USAGE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.root);
        Ok(removed)
    }
}

/// 缓存目录内的文件元信息。
struct CacheFile {
    path: PathBuf,
    size: u64,
    modified: SystemTime,
}

impl CacheFile {
    // 即使目录中已有恰好同名的非缓存文件，也不能因清理把用户资源删掉。
    fn remove_if_owned(&self) -> bool {
        let Some(name) = self.path.file_name().and_then(|v| v.to_str()) else {
            return false;
        };
        let Ok(bytes) = read_asset(&self.path, MAX_COVER_BYTES) else {
            return false;
        };
        let verified = if name.ends_with("_thumb.webp") {
            sniff_mime(&bytes) == Some("image/webp")
        } else {
            cache_hash(name) == Some(sha1_hex(&bytes).as_str())
        };
        verified && fs::remove_file(&self.path).is_ok()
    }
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
        if entry.file_name().to_str().and_then(cache_hash).is_none() {
            continue;
        }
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

/// 根据 MIME 选择文件扩展名。
///
/// # 参数
/// - `mime`：MIME 类型
///
/// # 返回值
/// - `&'static str`：扩展名（无点）
fn extension_for_mime(mime: &str) -> &'static str {
    crate::core::util::image_extension_for_mime(mime)
}

/// 通过魔数嗅探常见图片 MIME。
///
/// # 参数
/// - `bytes`：文件头
///
/// # 返回值
/// - `Option<&'static str>`：MIME
fn sniff_mime(bytes: &[u8]) -> Option<&'static str> {
    crate::core::util::sniff_image_mime_and_ext(bytes, None).map(|(mime, _)| mime)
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
