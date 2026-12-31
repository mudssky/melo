use std::borrow::Cow;
use std::collections::BTreeMap;
use std::io::BufReader;
use std::path::{Path, PathBuf};

use lofty::config::{ParseOptions, ParsingMode, WriteOptions};
use lofty::file::{AudioFile, FileType, TaggedFileExt};
use lofty::flac::FlacFile;
use lofty::id3::v2::{Frame, Id3v2Tag};
use lofty::mp4::{Atom, AtomData, AtomIdent, Ilst, Mp4File};
use lofty::mpeg::MpegFile;
use lofty::ogg::tag::VorbisComments;
use lofty::ogg::{OpusFile, VorbisFile};
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::prelude::*;
use lofty::probe::Probe;
use lofty::tag::{Tag, TagType};

use crate::core::error::{MeloError, MeloResult};
use crate::domain::library::lofty_reader::{
    LoftyMetadataReader, MELO_FIELD_PREFIX, MELO_TAG_KEY, MELO_TAGS_KEY, MP4_FREEFORM_MEAN,
};
use crate::domain::library::metadata::{EmbeddedArtwork, MetadataReader, SongMetadata};

/// 待写回音频文件本体的内嵌标签补丁（支持核心字段、标准扩展帧与 Melo 自定义标签/KV 字段）。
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
    /// 专辑艺术家。
    pub album_artist: Option<String>,
    /// 发行年份。
    pub year: Option<i32>,
    /// 流派。
    pub genre: Option<String>,
    /// 曲目号。
    pub track_no: Option<u32>,
    /// 碟片号。
    pub disc_no: Option<u32>,
    /// 节拍速度（BPM）。
    pub bpm: Option<u32>,
    /// 歌词/音频语言（如 `jp`、`zh`、`en`）。
    pub language: Option<String>,
    /// 主内容分组（`TIT1` / `GROUPING` / `©grp`）。
    pub grouping: Option<String>,
    /// 备注说明（`COMM` / `COMMENT` / `©cmt`）。
    pub comment: Option<String>,
    /// 作曲（`TCOM` / `COMPOSER` / `©wrt`）。
    pub composer: Option<String>,
    /// 作词（`TEXT` / `LYRICIST`）。
    pub lyricist: Option<String>,
    /// 编曲（`TIPL` / `ARRANGER`）。
    pub arranger: Option<String>,
    /// 是否属于合辑。
    pub compilation: Option<bool>,
    /// MusicBrainz 录音/曲目 UUID。
    pub musicbrainz_track_id: Option<String>,
    /// ISRC 国际标准录音代码。
    pub isrc: Option<String>,
    /// 歌词文本（支持纯文本或带 `[mm:ss.xx]` 时间轴的 LRC）。
    pub lyrics: Option<String>,
    /// 内嵌前置封面（替换原有 `CoverFront` 图片）。
    pub cover: Option<EmbeddedArtwork>,
    /// 若为 `Some(...)`，整体同步替换音频内的 `MELO_TAG` / `MELO_TAGS` 自定义标签槽。
    pub melo_tags: Option<Vec<String>>,
    /// 若为 `Some(...)`，整体同步替换音频内的 `MELO_FIELD_<KEY>` 自定义 KV 扩展槽。
    pub melo_custom_fields: Option<BTreeMap<String, String>>,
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

/// 将元数据、扩展标准帧、自定义标签/字段、封面或 LRC 歌词**原子写回**音频文件本体。
///
/// 安全流程：
/// 1. 校验只读保护开关（开启时直接拒绝）；
/// 2. 复制源文件至同目录临时文件（保留原扩展名并处于同一文件系统）；
/// 3. 通过 `lofty 0.26` 写入标准标签/封面/歌词；
/// 4. 若包含 `melo_tags` 或 `melo_custom_fields`，在同一临时文件上通过对应格式原生容器写入规范扩展槽；
/// 5. 用 `LoftyMetadataReader` 回读临时文件校验可读性与基础完整性；
/// 6. 原子 `rename` 替换原文件；任一步失败均自动清理临时文件，原文件保持完好。
///
/// # 参数
/// - `path`：目标音频文件路径
/// - `patch`：待写入的内嵌标签补丁
/// - `read_only`：目标路径是否处于只读保护
///
/// # 返回值
/// - `MeloResult<SongMetadata>`：回读验证通过后的最新元数据
pub fn write_embedded_tags_atomic(
    path: &Path,
    patch: &EmbeddedTagPatch,
    read_only: bool,
) -> MeloResult<SongMetadata> {
    if read_only {
        return Err(MeloError::LibraryReadOnly);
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
    let file_type = tagged_file.file_type();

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

    // 在同一临时文件上同步写入 Melo 自定义标签与 KV 扩展槽
    if patch.melo_tags.is_some() || patch.melo_custom_fields.is_some() {
        write_melo_extensions_to_temp(
            &tmp_path,
            file_type,
            patch.melo_tags.as_deref(),
            patch.melo_custom_fields.as_ref(),
        )?;
    }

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

/// 判断给定 `lofty::file::FileType` 是否属于支持安全原子替换内嵌封面的主力音频格式。
pub fn is_supported_cover_write_file_type(file_type: FileType) -> bool {
    matches!(
        file_type,
        FileType::Mpeg | FileType::Flac | FileType::Mp4 | FileType::Vorbis | FileType::Opus
    )
}

/// 仅原子替换音频文件主标签中的第一张内嵌封面（不触碰音频流、文本标签或其他副封面）。
///
/// 设计约束：
/// - 支持 MP3 / FLAC / M4A(MP4) / OGG Vorbis / Opus 五种主力容器；
/// - 针对部分工具写入为 `PictureType::Other` 的主封面，使用 `set_picture(0, ...)` 原位替换，
///   避免常规 `remove_picture_type(CoverFront)` 漏删旧大图导致文件不减反增；
/// - 替换前通过 `LoftyMetadataReader` 回读确认新封面已生效，并发变更时拒绝覆盖原文件。
///
/// # 参数
/// - `path`：目标音频文件路径
/// - `bytes`：压缩后的新封面字节
/// - `mime`：新封面 MIME（`image/jpeg` 或 `image/png`）
/// - `read_only`：目标路径是否处于只读保护
///
/// # 返回值
/// - `MeloResult<SongMetadata>`：回读验证通过后的最新元数据
pub fn replace_primary_embedded_cover_atomic(
    path: &Path,
    bytes: Vec<u8>,
    mime: &str,
    read_only: bool,
) -> MeloResult<SongMetadata> {
    if read_only {
        return Err(MeloError::LibraryReadOnly);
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
    let file_type = tagged_file.file_type();
    if !is_supported_cover_write_file_type(file_type) {
        return Err(MeloError::Message(format!(
            "unsupported_audio_format_for_cover_compress:{file_type:?}"
        )));
    }

    let expected_len = bytes.len();
    let parsed_mime = parse_mime_type(Some(mime), &bytes);
    let has_primary = tagged_file.primary_tag().is_some();
    let tag = if has_primary {
        tagged_file.primary_tag_mut()
    } else {
        tagged_file.first_tag_mut()
    }
    .ok_or_else(|| MeloError::Message("audio_tag_unavailable".to_string()))?;
    if tag.pictures().is_empty() {
        return Err(MeloError::Message("no_embedded_cover".to_string()));
    }
    let orig_pic_type = tag.pictures()[0].pic_type();
    let target_pic_type = if orig_pic_type == PictureType::Other {
        PictureType::CoverFront
    } else {
        orig_pic_type
    };
    let picture = Picture::unchecked(bytes)
        .pic_type(target_pic_type)
        .mime_type(parsed_mime)
        .description("Front Cover")
        .build();
    tag.set_picture(0, picture);

    tagged_file
        .save_to_path(&tmp_path, WriteOptions::default())
        .map_err(|err| MeloError::Message(format!("tag_save_failed: {err}")))?;

    let verified = LoftyMetadataReader
        .read(&tmp_path)
        .map_err(|err| MeloError::Message(format!("post_write_verify_failed: {err}")))?;
    let verified_len = verified
        .embedded_artwork
        .as_ref()
        .map(|art| art.bytes.len())
        .unwrap_or(0);
    if verified_len != expected_len {
        return Err(MeloError::Message(format!(
            "post_write_verify_failed: cover_size_mismatch({verified_len} != {expected_len})"
        )));
    }

    if super::repository::LibraryRepository::file_stats(path)? != before {
        return Err(MeloError::Message("audio_changed_during_write".into()));
    }
    std::fs::rename(&tmp_path, path)
        .map_err(|err| MeloError::Message(format!("atomic_replace_failed: {err}")))?;
    guard.disarm();

    Ok(verified)
}

/// 辅助函数：写入或清空单个可选文本 `ItemKey`（空字符串时移除该键）。
fn set_or_remove_text(tag: &mut Tag, key: ItemKey, value: &str) {
    let trimmed = value.trim();
    tag.remove_key(key);
    if !trimmed.is_empty() {
        tag.insert_text(key, trimmed.to_string());
    }
}

/// 将补丁字段应用到 `lofty::tag::Tag`。
fn apply_patch_to_tag(tag: &mut Tag, patch: &EmbeddedTagPatch) {
    let tag_type = tag.tag_type();
    if let Some(title) = &patch.title {
        tag.set_title(title.clone());
    }
    if let Some(artist) = &patch.artist {
        tag.set_artist(artist.clone());
    }
    if let Some(album) = &patch.album {
        tag.set_album(album.clone());
    }
    if let Some(album_artist) = &patch.album_artist {
        set_or_remove_text(tag, ItemKey::AlbumArtist, album_artist);
    }
    if let Some(year) = patch.year {
        tag.remove_key(ItemKey::RecordingDate);
        tag.remove_key(ItemKey::Year);
        if year > 0 {
            tag.insert_text(ItemKey::RecordingDate, year.to_string());
        }
    }
    if let Some(genre) = &patch.genre {
        let trimmed = genre.trim();
        if trimmed.is_empty() {
            tag.remove_genre();
        } else {
            tag.set_genre(trimmed.to_string());
        }
    }
    if let Some(track_no) = patch.track_no {
        if track_no == 0 {
            tag.remove_track();
        } else {
            tag.set_track(track_no);
        }
    }
    if let Some(disc_no) = patch.disc_no {
        if disc_no == 0 {
            tag.remove_disk();
        } else {
            tag.set_disk(disc_no);
        }
    }
    if let Some(bpm) = patch.bpm {
        tag.remove_key(ItemKey::Bpm);
        tag.remove_key(ItemKey::IntegerBpm);
        if bpm > 0 {
            let key = if matches!(tag_type, TagType::Id3v2 | TagType::Mp4Ilst) {
                ItemKey::IntegerBpm
            } else {
                ItemKey::Bpm
            };
            tag.insert_text(key, bpm.to_string());
        }
    }
    if let Some(language) = &patch.language {
        set_or_remove_text(tag, ItemKey::Language, language);
    }
    if let Some(grouping) = &patch.grouping {
        tag.remove_key(ItemKey::AppleId3v2ContentGroup);
        set_or_remove_text(tag, ItemKey::ContentGroup, grouping);
    }
    if let Some(comment) = &patch.comment {
        set_or_remove_text(tag, ItemKey::Comment, comment);
    }
    if let Some(composer) = &patch.composer {
        set_or_remove_text(tag, ItemKey::Composer, composer);
    }
    if let Some(lyricist) = &patch.lyricist {
        set_or_remove_text(tag, ItemKey::Lyricist, lyricist);
    }
    if let Some(arranger) = &patch.arranger {
        set_or_remove_text(tag, ItemKey::Arranger, arranger);
    }
    if let Some(compilation) = patch.compilation {
        tag.remove_key(ItemKey::FlagCompilation);
        tag.insert_text(
            ItemKey::FlagCompilation,
            if compilation { "1" } else { "0" }.to_string(),
        );
    }
    if let Some(mbid) = &patch.musicbrainz_track_id {
        set_or_remove_text(tag, ItemKey::MusicBrainzRecordingId, mbid);
    }
    if let Some(isrc) = &patch.isrc {
        set_or_remove_text(tag, ItemKey::Isrc, isrc);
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

/// 将 `MELO_TAG` / `MELO_TAGS` 与 `MELO_FIELD_<KEY>` 写入 VorbisComments。
fn apply_melo_extensions_to_vorbis(
    vc: &mut VorbisComments,
    melo_tags: Option<&[String]>,
    melo_fields: Option<&BTreeMap<String, String>>,
) {
    if let Some(tags) = melo_tags {
        let keys_to_remove: Vec<String> = vc
            .items()
            .filter(|(k, _)| {
                k.eq_ignore_ascii_case(MELO_TAG_KEY) || k.eq_ignore_ascii_case(MELO_TAGS_KEY)
            })
            .map(|(k, _)| k.to_string())
            .collect();
        for k in keys_to_remove {
            vc.remove(&k).for_each(drop);
        }
        for tag in tags {
            let trimmed = tag.trim();
            if !trimmed.is_empty() {
                vc.push(MELO_TAG_KEY.to_string(), trimmed.to_string());
            }
        }
    }

    if let Some(fields) = melo_fields {
        let keys_to_remove: Vec<String> = vc
            .items()
            .filter(|(k, _)| {
                k.len() > MELO_FIELD_PREFIX.len()
                    && k[..MELO_FIELD_PREFIX.len()].eq_ignore_ascii_case(MELO_FIELD_PREFIX)
            })
            .map(|(k, _)| k.to_string())
            .collect();
        for k in keys_to_remove {
            vc.remove(&k).for_each(drop);
        }
        for (k, v) in fields {
            let norm_key = k.trim().to_ascii_uppercase();
            let norm_val = v.trim();
            if !norm_key.is_empty() && !norm_val.is_empty() {
                vc.push(
                    format!("{MELO_FIELD_PREFIX}{norm_key}"),
                    norm_val.to_string(),
                );
            }
        }
    }
}

/// 将 `MELO_TAGS` 与 `MELO_FIELD_<KEY>` 写入 ID3v2 TXXX 用户文本帧。
fn apply_melo_extensions_to_id3v2(
    id3: &mut Id3v2Tag,
    melo_tags: Option<&[String]>,
    melo_fields: Option<&BTreeMap<String, String>>,
) {
    if let Some(tags) = melo_tags {
        let old_descs: Vec<String> = (&*id3)
            .into_iter()
            .filter_map(|f| match f {
                Frame::UserText(ut)
                    if ut.description.eq_ignore_ascii_case(MELO_TAGS_KEY)
                        || ut.description.eq_ignore_ascii_case(MELO_TAG_KEY) =>
                {
                    Some(ut.description.to_string())
                }
                _ => None,
            })
            .collect();
        for desc in old_descs {
            id3.remove_user_text(&desc);
        }
        let cleaned: Vec<&str> = tags
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect();
        if !cleaned.is_empty() {
            id3.insert_user_text(MELO_TAGS_KEY.to_string(), cleaned.join("; "));
        }
    }

    if let Some(fields) = melo_fields {
        let old_descs: Vec<String> = (&*id3)
            .into_iter()
            .filter_map(|f| match f {
                Frame::UserText(ut)
                    if ut.description.len() > MELO_FIELD_PREFIX.len()
                        && ut.description[..MELO_FIELD_PREFIX.len()]
                            .eq_ignore_ascii_case(MELO_FIELD_PREFIX) =>
                {
                    Some(ut.description.to_string())
                }
                _ => None,
            })
            .collect();
        for desc in old_descs {
            id3.remove_user_text(&desc);
        }
        for (k, v) in fields {
            let norm_key = k.trim().to_ascii_uppercase();
            let norm_val = v.trim();
            if !norm_key.is_empty() && !norm_val.is_empty() {
                id3.insert_user_text(
                    format!("{MELO_FIELD_PREFIX}{norm_key}"),
                    norm_val.to_string(),
                );
            }
        }
    }
}

/// 将 `MELO_TAGS` 与 `MELO_FIELD_<KEY>` 写入 MP4 iTunes freeform 原子。
fn apply_melo_extensions_to_mp4(
    ilst: &mut Ilst,
    melo_tags: Option<&[String]>,
    melo_fields: Option<&BTreeMap<String, String>>,
) {
    if let Some(tags) = melo_tags {
        let old_idents: Vec<AtomIdent<'static>> = (&*ilst)
            .into_iter()
            .filter_map(|a| match a.ident() {
                AtomIdent::Freeform { mean, name }
                    if name.eq_ignore_ascii_case(MELO_TAGS_KEY)
                        || name.eq_ignore_ascii_case(MELO_TAG_KEY) =>
                {
                    Some(AtomIdent::Freeform {
                        mean: Cow::Owned(mean.to_string()),
                        name: Cow::Owned(name.to_string()),
                    })
                }
                _ => None,
            })
            .collect();
        for ident in old_idents {
            ilst.remove(&ident).for_each(drop);
        }
        let cleaned: Vec<&str> = tags
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect();
        if !cleaned.is_empty() {
            ilst.insert(Atom::new(
                AtomIdent::Freeform {
                    mean: Cow::Borrowed(MP4_FREEFORM_MEAN),
                    name: Cow::Borrowed(MELO_TAGS_KEY),
                },
                AtomData::UTF8(cleaned.join("; ")),
            ));
        }
    }

    if let Some(fields) = melo_fields {
        let old_idents: Vec<AtomIdent<'static>> = (&*ilst)
            .into_iter()
            .filter_map(|a| match a.ident() {
                AtomIdent::Freeform { mean, name }
                    if name.len() > MELO_FIELD_PREFIX.len()
                        && name[..MELO_FIELD_PREFIX.len()]
                            .eq_ignore_ascii_case(MELO_FIELD_PREFIX) =>
                {
                    Some(AtomIdent::Freeform {
                        mean: Cow::Owned(mean.to_string()),
                        name: Cow::Owned(name.to_string()),
                    })
                }
                _ => None,
            })
            .collect();
        for ident in old_idents {
            ilst.remove(&ident).for_each(drop);
        }
        for (k, v) in fields {
            let norm_key = k.trim().to_ascii_uppercase();
            let norm_val = v.trim();
            if !norm_key.is_empty() && !norm_val.is_empty() {
                ilst.insert(Atom::new(
                    AtomIdent::Freeform {
                        mean: Cow::Borrowed(MP4_FREEFORM_MEAN),
                        name: Cow::Owned(format!("{MELO_FIELD_PREFIX}{norm_key}")),
                    },
                    AtomData::UTF8(norm_val.to_string()),
                ));
            }
        }
    }
}

/// 将 Melo 自定义标签与 KV 扩展槽写入临时音频文件。
fn write_melo_extensions_to_temp(
    tmp_path: &Path,
    file_type: FileType,
    melo_tags: Option<&[String]>,
    melo_fields: Option<&BTreeMap<String, String>>,
) -> MeloResult<()> {
    let opts = ParseOptions::new().parsing_mode(ParsingMode::Relaxed);
    match file_type {
        FileType::Flac => {
            let file = std::fs::File::open(tmp_path)
                .map_err(|e| MeloError::Message(format!("open_ext_temp_failed: {e}")))?;
            let mut reader = BufReader::new(file);
            let mut flac = FlacFile::read_from(&mut reader, opts)
                .map_err(|e| MeloError::Message(format!("read_flac_ext_failed: {e}")))?;
            drop(reader);
            if flac.vorbis_comments().is_none() {
                flac.set_vorbis_comments(VorbisComments::new());
            }
            if let Some(vc) = flac.vorbis_comments_mut() {
                apply_melo_extensions_to_vorbis(vc, melo_tags, melo_fields);
            }
            flac.save_to_path(tmp_path, WriteOptions::default())
                .map_err(|e| MeloError::Message(format!("save_flac_ext_failed: {e}")))?;
        }
        FileType::Mpeg => {
            let file = std::fs::File::open(tmp_path)
                .map_err(|e| MeloError::Message(format!("open_ext_temp_failed: {e}")))?;
            let mut reader = BufReader::new(file);
            let mut mp3 = MpegFile::read_from(&mut reader, opts)
                .map_err(|e| MeloError::Message(format!("read_mp3_ext_failed: {e}")))?;
            drop(reader);
            if mp3.id3v2().is_none() {
                mp3.set_id3v2(Id3v2Tag::new());
            }
            if let Some(id3) = mp3.id3v2_mut() {
                apply_melo_extensions_to_id3v2(id3, melo_tags, melo_fields);
            }
            mp3.save_to_path(tmp_path, WriteOptions::default())
                .map_err(|e| MeloError::Message(format!("save_mp3_ext_failed: {e}")))?;
        }
        FileType::Mp4 => {
            let file = std::fs::File::open(tmp_path)
                .map_err(|e| MeloError::Message(format!("open_ext_temp_failed: {e}")))?;
            let mut reader = BufReader::new(file);
            let mut mp4 = Mp4File::read_from(&mut reader, opts)
                .map_err(|e| MeloError::Message(format!("read_mp4_ext_failed: {e}")))?;
            drop(reader);
            if mp4.ilst().is_none() {
                mp4.set_ilst(Ilst::new());
            }
            if let Some(ilst) = mp4.ilst_mut() {
                apply_melo_extensions_to_mp4(ilst, melo_tags, melo_fields);
            }
            mp4.save_to_path(tmp_path, WriteOptions::default())
                .map_err(|e| MeloError::Message(format!("save_mp4_ext_failed: {e}")))?;
        }
        FileType::Vorbis => {
            let file = std::fs::File::open(tmp_path)
                .map_err(|e| MeloError::Message(format!("open_ext_temp_failed: {e}")))?;
            let mut reader = BufReader::new(file);
            let mut ogg = VorbisFile::read_from(&mut reader, opts)
                .map_err(|e| MeloError::Message(format!("read_ogg_ext_failed: {e}")))?;
            drop(reader);
            apply_melo_extensions_to_vorbis(ogg.vorbis_comments_mut(), melo_tags, melo_fields);
            ogg.save_to_path(tmp_path, WriteOptions::default())
                .map_err(|e| MeloError::Message(format!("save_ogg_ext_failed: {e}")))?;
        }
        FileType::Opus => {
            let file = std::fs::File::open(tmp_path)
                .map_err(|e| MeloError::Message(format!("open_ext_temp_failed: {e}")))?;
            let mut reader = BufReader::new(file);
            let mut opus = OpusFile::read_from(&mut reader, opts)
                .map_err(|e| MeloError::Message(format!("read_opus_ext_failed: {e}")))?;
            drop(reader);
            apply_melo_extensions_to_vorbis(opus.vorbis_comments_mut(), melo_tags, melo_fields);
            opus.save_to_path(tmp_path, WriteOptions::default())
                .map_err(|e| MeloError::Message(format!("save_opus_ext_failed: {e}")))?;
        }
        _ => {}
    }
    Ok(())
}

/// 规范化待内嵌的封面字节与 MIME：若原图为 WebP（部分播放器对 ID3v2/MP4 WebP 支持有限），
/// 自动经 `image` 转码为无损 PNG（含透明通道）或高画质 JPEG，保证跨播放器 100% 展示。
fn normalize_cover_for_embedding(mime: Option<&str>, bytes: &[u8]) -> (Vec<u8>, MimeType) {
    let is_webp = matches!(
        crate::core::util::sniff_image_mime_and_ext(bytes, mime),
        Some(("image/webp", _))
    );
    if is_webp && let Ok(img) = image::load_from_memory(bytes) {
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
    match crate::core::util::sniff_image_mime_and_ext(bytes, None).map(|(m, _)| m) {
        Some("image/png") => MimeType::Png,
        Some("image/gif") => MimeType::Gif,
        Some("image/bmp") => MimeType::Bmp,
        _ => MimeType::Jpeg,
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
