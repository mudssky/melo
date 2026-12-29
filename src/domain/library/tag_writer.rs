use std::path::{Path, PathBuf};

use lofty::config::WriteOptions;
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::prelude::*;
use lofty::probe::Probe;
use lofty::tag::Tag;

use crate::core::error::{MeloError, MeloResult};
use crate::domain::library::lofty_reader::LoftyMetadataReader;
use crate::domain::library::metadata::{EmbeddedArtwork, MetadataReader, SongMetadata};

/// 待写回音频文件本体的内嵌标签补丁。
///
/// 所有字段均为可选：仅 `Some(...)` 字段会被更新，未提供的字段保持原值不动。
#[derive(Debug, Clone, Default)]
pub struct EmbeddedTagPatch {
    /// 歌曲标题。
    pub title: Option<String>,
    /// 艺术家名。
    pub artist: Option<String>,
    /// 专辑名。
    pub album: Option<String>,
    /// 流派。
    pub genre: Option<String>,
    /// 曲目号。
    pub track_no: Option<u32>,
    /// 碟片号。
    pub disc_no: Option<u32>,
    /// 歌词文本（支持纯文本或带 `[mm:ss.xx]` 时间轴的 LRC）。
    pub lyrics: Option<String>,
    /// 内嵌前置封面（替换原有 `CoverFront` 图片）。
    pub cover: Option<EmbeddedArtwork>,
}

/// 临时文件 RAII 清理守卫：在未显式提交（`disarm`）时自动删除残余临时文件。
struct TempFileGuard {
    path: PathBuf,
    armed: bool,
}

impl TempFileGuard {
    fn new(path: PathBuf) -> Self {
        Self { path, armed: true }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// 将元数据、封面或 LRC 歌词**原子写回**音频文件本体。
///
/// 安全流程：
/// 1. 校验全局 `read_only` 保护开关（开启时直接拒绝）；
/// 2. 复制源文件至同目录临时文件（保留原扩展名并处于同一文件系统）；
/// 3. 通过 `lofty 0.26` 写入标签/封面/歌词；
/// 4. 用 `LoftyMetadataReader` 回读临时文件校验可读性与基础完整性；
/// 5. 原子 `rename` 替换原文件；任一步失败均自动清理临时文件，原文件保持完好。
///
/// # 参数
/// - `path`：目标音频文件路径
/// - `patch`：待写入的内嵌标签补丁
/// - `read_only`：全局只读保护开关（来自 `settings.library.read_only`）
///
/// # 返回值
/// - `MeloResult<SongMetadata>`：回读验证通过后的最新元数据
pub fn write_embedded_tags_atomic(
    path: &Path,
    patch: &EmbeddedTagPatch,
    read_only: bool,
) -> MeloResult<SongMetadata> {
    if read_only {
        return Err(MeloError::Message(
            "library_read_only: embedded tag write blocked".to_string(),
        ));
    }

    if !path.is_file() {
        return Err(MeloError::Message(format!(
            "audio_file_not_found: {}",
            path.display()
        )));
    }

    let mut source = super::assets::safe_file(path)?;
    let before = super::repository::LibraryRepository::file_stats(path)?;
    let tmp_path = build_sibling_temp_path(path);
    let mut temp = std::fs::File::create_new(&tmp_path)
        .map_err(|e| MeloError::Message(format!("create_temp_failed: {e}")))?;
    let mut guard = TempFileGuard::new(tmp_path.clone());
    std::io::copy(&mut source, &mut temp)
        .map_err(|e| MeloError::Message(format!("copy_to_temp_failed: {e}")))?;
    temp.set_permissions(
        source
            .metadata()
            .map_err(|e| MeloError::Message(e.to_string()))?
            .permissions(),
    )
    .map_err(|e| MeloError::Message(e.to_string()))?;
    drop(temp);
    drop(source);

    let mut tagged_file = Probe::open(&tmp_path)
        .map_err(|err| MeloError::Message(format!("probe_open_failed: {err}")))?
        .read()
        .map_err(|err| MeloError::Message(format!("probe_read_failed: {err}")))?;

    let primary_tag_type = tagged_file.primary_tag_type();
    if tagged_file.primary_tag_mut().is_none() {
        tagged_file.insert_tag(Tag::new(primary_tag_type));
    }

    if let Some(tag) = tagged_file.primary_tag_mut() {
        apply_patch_to_tag(tag, patch);
    } else if let Some(tag) = tagged_file.first_tag_mut() {
        apply_patch_to_tag(tag, patch);
    } else {
        return Err(MeloError::Message("audio_tag_unavailable".to_string()));
    }

    tagged_file
        .save_to_path(&tmp_path, WriteOptions::default())
        .map_err(|err| MeloError::Message(format!("tag_save_failed: {err}")))?;

    // 替换原文件前必须重新探测并回读，确保文件头与音频流元数据完整无损。
    let verified = LoftyMetadataReader
        .read(&tmp_path)
        .map_err(|err| MeloError::Message(format!("post_write_verify_failed: {err}")))?;

    if let Some(expected_title) = patch
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && verified.title != expected_title
    {
        return Err(MeloError::Message(
            "post_write_verify_failed: title_mismatch".to_string(),
        ));
    }

    if super::repository::LibraryRepository::file_stats(path)? != before {
        return Err(MeloError::Message("audio_changed_during_write".into()));
    }
    std::fs::rename(&tmp_path, path)
        .map_err(|err| MeloError::Message(format!("atomic_replace_failed: {err}")))?;
    guard.disarm();

    Ok(verified)
}

/// 将补丁字段应用到 `lofty::tag::Tag`。
fn apply_patch_to_tag(tag: &mut Tag, patch: &EmbeddedTagPatch) {
    if let Some(title) = &patch.title {
        tag.set_title(title.clone());
    }
    if let Some(artist) = &patch.artist {
        tag.set_artist(artist.clone());
    }
    if let Some(album) = &patch.album {
        tag.set_album(album.clone());
    }
    if let Some(genre) = &patch.genre {
        tag.set_genre(genre.clone());
    }
    if let Some(track_no) = patch.track_no {
        tag.set_track(track_no);
    }
    if let Some(disc_no) = patch.disc_no {
        tag.set_disk(disc_no);
    }
    if let Some(lyrics) = &patch.lyrics {
        tag.remove_key(ItemKey::UnsyncLyrics);
        tag.remove_key(ItemKey::Lyrics);
        tag.insert_text(ItemKey::UnsyncLyrics, lyrics.clone());
    }
    if let Some(cover) = &patch.cover {
        tag.remove_picture_type(PictureType::CoverFront);
        let (bytes, mime) = normalize_cover_for_embedding(cover.mime.as_deref(), &cover.bytes);
        let picture = Picture::unchecked(bytes)
            .pic_type(PictureType::CoverFront)
            .mime_type(mime)
            .description("Front Cover")
            .build();
        tag.push_picture(picture);
    }
}

/// 规范化待内嵌的封面字节与 MIME：若原图为 WebP（部分播放器对 ID3v2/MP4 WebP 支持有限），
/// 自动经 `image` 转码为无损 PNG（含透明通道）或高画质 JPEG，保证跨播放器 100% 展示。
fn normalize_cover_for_embedding(mime: Option<&str>, bytes: &[u8]) -> (Vec<u8>, MimeType) {
    let is_webp = bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP";
    let mime_is_webp = mime.is_some_and(|m| m.trim().eq_ignore_ascii_case("image/webp"));
    if (is_webp || mime_is_webp)
        && let Ok(img) = image::load_from_memory(bytes)
    {
        let has_alpha = img.color().has_alpha();
        let mut out = std::io::Cursor::new(Vec::new());
        if has_alpha {
            if img.write_to(&mut out, image::ImageFormat::Png).is_ok() {
                return (out.into_inner(), MimeType::Png);
            }
        } else {
            let rgb = img.to_rgb8();
            let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92);
            if encoder.encode_image(&rgb).is_ok() {
                return (out.into_inner(), MimeType::Jpeg);
            }
        }
    }
    (bytes.to_vec(), parse_mime_type(mime, bytes))
}

/// 解析或按文件头魔数推断封面 MIME 类型。
fn parse_mime_type(mime: Option<&str>, bytes: &[u8]) -> MimeType {
    if let Some(raw) = mime {
        match raw.trim().to_ascii_lowercase().as_str() {
            "image/jpeg" | "image/jpg" => return MimeType::Jpeg,
            "image/png" => return MimeType::Png,
            "image/gif" => return MimeType::Gif,
            "image/bmp" => return MimeType::Bmp,
            "image/tiff" => return MimeType::Tiff,
            _ => {}
        }
    }
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        MimeType::Png
    } else if bytes.starts_with(b"GIF8") {
        MimeType::Gif
    } else {
        MimeType::Jpeg
    }
}

/// 在源文件同目录下生成保留扩展名的临时文件路径，确保同一文件系统可原子 rename。
fn build_sibling_temp_path(path: &Path) -> PathBuf {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("audio");
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("tmp");
    let suffix = uuid::Uuid::new_v4().simple();
    parent.join(format!(".{stem}.melo-tmp-{suffix}.{ext}"))
}

#[cfg(test)]
mod tests;
