use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufReader, Seek, SeekFrom};

use lofty::config::{ParseOptions, ParsingMode};
use lofty::file::FileType;
use lofty::flac::FlacFile;
use lofty::id3::v2::Frame;
use lofty::mp4::{AtomData, AtomIdent, Mp4File};
use lofty::mpeg::MpegFile;
use lofty::ogg::{OpusFile, VorbisFile};
use lofty::prelude::*;
use lofty::probe::Probe;
use lofty::tag::Tag;

use crate::core::error::{MeloError, MeloResult};
use crate::domain::library::metadata::{
    EmbeddedArtwork, LyricsSourceKind, MetadataReader, SongMetadata,
};

#[cfg(test)]
mod tests;

/// 音频内嵌 Melo 自定义标签的多值键（Vorbis Comment 首选）。
pub const MELO_TAG_KEY: &str = "MELO_TAG";
/// 音频内嵌 Melo 自定义标签的分号拼接键（ID3v2 TXXX / MP4 freeform / Vorbis 兼容）。
pub const MELO_TAGS_KEY: &str = "MELO_TAGS";
/// 音频内嵌 Melo 自定义 KV 字段键前缀（实际键为 `MELO_FIELD_<UPPER_KEY>`）。
pub const MELO_FIELD_PREFIX: &str = "MELO_FIELD_";
/// MP4 iTunes freeform 命名空间。
pub const MP4_FREEFORM_MEAN: &str = "com.apple.iTunes";

/// 基于 `Lofty` 的真实元数据读取器。
pub struct LoftyMetadataReader;

impl LoftyMetadataReader {
    /// 打开并容错解析音频文件：
    /// 1. 优先通过文件头魔数探测真实格式（兼容扩展名误标的文件）；
    /// 2. 魔数无法识别时（例如 ID3v2 标签后存在大段 junk 填充导致无法直窥 MPEG 同步帧），回退使用扩展名提示；
    /// 3. 默认解析模式失败时，回退 `ParsingMode::Relaxed` 重试一次以兼容非严格第三方标签。
    ///
    /// # 参数
    /// - `path`：音频文件路径
    ///
    /// # 返回值
    /// - `MeloResult<lofty::file::TaggedFile>`：解析完成的带标签音频对象
    fn open_tagged_file(path: &std::path::Path) -> MeloResult<lofty::file::TaggedFile> {
        let ext_hint = path
            .extension()
            .and_then(|ext| ext.to_str())
            .and_then(FileType::from_ext);

        let file = crate::domain::library::assets::safe_file(path)?;
        let mut reader = BufReader::new(file);
        let mut probe = Probe::new(&mut reader)
            .guess_file_type()
            .map_err(|err| MeloError::Message(err.to_string()))?;

        let guessed = probe.file_type();
        if guessed.is_none()
            && let Some(ft) = ext_hint
        {
            probe = probe.set_file_type(ft);
        }

        let resolved_type = probe.file_type().or(ext_hint);
        match probe.read() {
            Ok(tagged) => Ok(tagged),
            Err(first_err) => {
                // 宽容模式二次尝试（支持畸形 ID3 字段与长 junk 间隔）
                if reader.seek(SeekFrom::Start(0)).is_ok() {
                    let retry = Probe::new(&mut reader)
                        .options(ParseOptions::new().parsing_mode(ParsingMode::Relaxed));
                    let retry_opt = match resolved_type {
                        Some(ft) => Some(retry.set_file_type(ft)),
                        None => retry.guess_file_type().ok(),
                    };
                    if let Some(p) = retry_opt
                        && let Ok(tagged) = p.read()
                    {
                        return Ok(tagged);
                    }
                }
                Err(MeloError::Message(first_err.to_string()))
            }
        }
    }

    /// 从标签中提取第一张内嵌封面。
    ///
    /// # 参数
    /// - `tag`：Lofty 标签对象
    ///
    /// # 返回值
    /// - `Option<EmbeddedArtwork>`：提取到的封面数据
    fn embedded_artwork(tag: &Tag) -> Option<EmbeddedArtwork> {
        let picture = tag.pictures().first()?;
        Some(EmbeddedArtwork {
            mime: picture
                .mime_type()
                .map(|mime_type: &lofty::picture::MimeType| mime_type.as_str().to_string()),
            bytes: picture.data().to_vec(),
        })
    }

    /// 根据路径推断音频格式字符串。
    ///
    /// # 参数
    /// - `path`：音频文件路径
    ///
    /// # 返回值
    /// - `Option<String>`：小写格式字符串
    fn format_from_path(path: &std::path::Path) -> Option<String> {
        path.extension()
            .and_then(|extension| extension.to_str())
            .map(|extension| extension.to_lowercase())
    }

    /// 跨标签容器读取首个非空标准字符串字段。
    fn first_non_empty_string(
        tagged_file: &lofty::file::TaggedFile,
        keys: &[ItemKey],
    ) -> Option<String> {
        for tag in tagged_file.tags() {
            for &key in keys {
                if let Some(v) = tag.get_string(key).map(str::trim).filter(|s| !s.is_empty()) {
                    return Some(v.to_string());
                }
            }
        }
        None
    }

    /// 提取 BPM（兼容 Vorbis `BPM` 浮点/整数、ID3v2 `TBPM` 与 MP4 `tmpo`）。
    fn extract_bpm(tagged_file: &lofty::file::TaggedFile) -> Option<u32> {
        let raw = Self::first_non_empty_string(tagged_file, &[ItemKey::Bpm, ItemKey::IntegerBpm])?;
        let parsed = raw.parse::<f64>().ok()?;
        if !parsed.is_finite() || parsed <= 0.0 || parsed > 1000.0 {
            return None;
        }
        Some(parsed.round() as u32)
    }

    /// 提取合辑标记（`1` / `true` / `yes`）。
    fn extract_compilation(tagged_file: &lofty::file::TaggedFile) -> bool {
        Self::first_non_empty_string(tagged_file, &[ItemKey::FlagCompilation]).is_some_and(|raw| {
            matches!(
                raw.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes"
            )
        })
    }

    /// 解析 `MELO_TAGS` 分号/换行分隔文本并去重插入标签集合。
    fn collect_melo_tag_list(raw: &str, out: &mut BTreeSet<String>) {
        for part in raw.split([';', '\n']) {
            let trimmed = part.trim();
            if !trimmed.is_empty() {
                out.insert(trimmed.to_string());
            }
        }
    }

    /// 解析单条音频扩展键值对（识别 `MELO_TAG`、`MELO_TAGS` 与 `MELO_FIELD_<KEY>`）。
    fn consume_melo_kv(
        key: &str,
        value: &str,
        tags_out: &mut BTreeSet<String>,
        fields_out: &mut BTreeMap<String, String>,
    ) {
        let k = key.trim();
        let v = value.trim();
        if k.is_empty() || v.is_empty() {
            return;
        }
        if k.eq_ignore_ascii_case(MELO_TAG_KEY) {
            tags_out.insert(v.to_string());
        } else if k.eq_ignore_ascii_case(MELO_TAGS_KEY) {
            Self::collect_melo_tag_list(v, tags_out);
        } else if k.len() > MELO_FIELD_PREFIX.len()
            && k[..MELO_FIELD_PREFIX.len()].eq_ignore_ascii_case(MELO_FIELD_PREFIX)
        {
            let field_key = k[MELO_FIELD_PREFIX.len()..].trim().to_ascii_lowercase();
            if !field_key.is_empty() {
                fields_out.insert(field_key, v.to_string());
            }
        }
    }

    /// 读取音频文件内嵌的 Melo 扩展标签与自定义字段（支持 FLAC / MP3 / MP4 / Ogg Vorbis / Opus）。
    ///
    /// # 参数
    /// - `path`：本地音频文件路径
    /// - `file_type`：已探测的音频格式类型
    ///
    /// # 返回值
    /// - `(Vec<String>, BTreeMap<String, String>)`：`(embedded_tags, embedded_custom_fields)`
    pub(crate) fn read_melo_extensions(
        path: &std::path::Path,
        file_type: FileType,
    ) -> (Vec<String>, BTreeMap<String, String>) {
        let Ok(file) = crate::domain::library::assets::safe_file(path) else {
            return (Vec::new(), BTreeMap::new());
        };
        let mut reader = BufReader::new(file);
        let opts = ParseOptions::new()
            .read_properties(false)
            .parsing_mode(ParsingMode::Relaxed);

        let mut tags = BTreeSet::new();
        let mut fields = BTreeMap::new();

        match file_type {
            FileType::Flac => {
                if let Ok(flac) = FlacFile::read_from(&mut reader, opts) {
                    if let Some(vc) = flac.vorbis_comments() {
                        for (k, v) in vc.items() {
                            Self::consume_melo_kv(k, v, &mut tags, &mut fields);
                        }
                    }
                    if let Some(id3) = flac.id3v2() {
                        for frame in id3 {
                            if let Frame::UserText(ut) = frame {
                                Self::consume_melo_kv(
                                    &ut.description,
                                    &ut.content,
                                    &mut tags,
                                    &mut fields,
                                );
                            }
                        }
                    }
                }
            }
            FileType::Mpeg => {
                if let Ok(mp3) = MpegFile::read_from(&mut reader, opts)
                    && let Some(id3) = mp3.id3v2()
                {
                    for frame in id3 {
                        if let Frame::UserText(ut) = frame {
                            Self::consume_melo_kv(
                                &ut.description,
                                &ut.content,
                                &mut tags,
                                &mut fields,
                            );
                        }
                    }
                }
            }
            FileType::Mp4 => {
                if let Ok(mp4) = Mp4File::read_from(&mut reader, opts)
                    && let Some(ilst) = mp4.ilst()
                {
                    for atom in ilst {
                        if let AtomIdent::Freeform { name, .. } = atom.ident() {
                            for data in atom.data() {
                                if let AtomData::UTF8(text) = data {
                                    Self::consume_melo_kv(
                                        name.as_ref(),
                                        text.as_str(),
                                        &mut tags,
                                        &mut fields,
                                    );
                                }
                            }
                        }
                    }
                }
            }
            FileType::Vorbis => {
                if let Ok(ogg) = VorbisFile::read_from(&mut reader, opts) {
                    for (k, v) in ogg.vorbis_comments().items() {
                        Self::consume_melo_kv(k, v, &mut tags, &mut fields);
                    }
                }
            }
            FileType::Opus => {
                if let Ok(opus) = OpusFile::read_from(&mut reader, opts) {
                    for (k, v) in opus.vorbis_comments().items() {
                        Self::consume_melo_kv(k, v, &mut tags, &mut fields);
                    }
                }
            }
            _ => {}
        }

        (tags.into_iter().collect(), fields)
    }

    /// 从音频已有标签中免费只读提取 `ACOUSTID_ID` 与 `ACOUSTID_FINGERPRINT`。
    ///
    /// 兼容 Picard / beets / foobar2000 等常见打标工具在 ID3v2 TXXX、Vorbis Comment、
    /// MP4 freeform 中使用的大小写与空格/下划线变体（如 `Acoustid Id`、`ACOUSTID_ID`）。
    ///
    /// # 参数
    /// - `tagged_file`：已解析的音频标签容器
    ///
    /// # 返回值
    /// - `(Option<String>, Option<String>)`：`(acoustid_id, acoustid_fingerprint)`
    fn extract_acoustid_tags(
        tagged_file: &lofty::file::TaggedFile,
    ) -> (Option<String>, Option<String>) {
        let mut acoustid_id = None;
        let mut acoustid_fp = None;

        for tag in tagged_file.tags() {
            if acoustid_id.is_none() {
                acoustid_id = tag
                    .get_string(ItemKey::AcoustId)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
            }
            if acoustid_fp.is_none() {
                acoustid_fp = tag
                    .get_string(ItemKey::AcoustIdFingerprint)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
            }
            if acoustid_id.is_some() && acoustid_fp.is_some() {
                break;
            }
        }

        (acoustid_id, acoustid_fp)
    }

    /// 极速只读提取音频文件中的 `ACOUSTID_ID` 与 `ACOUSTID_FINGERPRINT` 标签（不解析封面、歌词与音频帧）。
    ///
    /// # 参数
    /// - `path`：本地音频文件路径
    ///
    /// # 返回值
    /// - `MeloResult<(Option<String>, Option<String>)>`：`(acoustid_id, acoustid_fingerprint)`
    pub fn read_acoustid_tags(
        path: &std::path::Path,
    ) -> MeloResult<(Option<String>, Option<String>)> {
        let tagged_file = Self::open_tagged_file(path)?;
        Ok(Self::extract_acoustid_tags(&tagged_file))
    }
}

impl MetadataReader for LoftyMetadataReader {
    /// 从音频文件读取真实元数据（含标准扩展帧与 Melo 扩展标签/自定义字段）。
    ///
    /// # 参数
    /// - `path`：音频文件路径
    ///
    /// # 返回值
    /// - `MeloResult<SongMetadata>`：解析后的歌曲元数据
    fn read(&self, path: &std::path::Path) -> MeloResult<SongMetadata> {
        let tagged_file = Self::open_tagged_file(path)?;
        let file_type = tagged_file.file_type();

        let tag = tagged_file
            .primary_tag()
            .or_else(|| tagged_file.first_tag());
        let lyrics = tag
            .and_then(|tag| tag.get_string(ItemKey::UnsyncLyrics))
            .or_else(|| tag.and_then(|tag| tag.get_string(ItemKey::Lyrics)))
            .map(|value| value.to_string());
        let lyrics_format = lyrics.as_deref().map(|raw| {
            if crate::domain::library::lyrics::has_lrc_timestamps(raw) {
                "lrc".to_string()
            } else {
                "plain".to_string()
            }
        });
        let properties = tagged_file.properties();
        let title = tag
            .and_then(|tag| tag.title().map(|value| value.to_string()))
            .or_else(|| {
                path.file_stem()
                    .and_then(|stem| stem.to_str())
                    .map(|stem| stem.to_string())
            })
            .ok_or_else(|| MeloError::Message("无法为音频文件解析标题".to_string()))?;

        let (acoustid_id, acoustid_fingerprint) = Self::extract_acoustid_tags(&tagged_file);
        let (embedded_tags, embedded_custom_fields) = Self::read_melo_extensions(path, file_type);

        Ok(SongMetadata {
            title,
            artist: tag.and_then(|tag| tag.artist().map(|value| value.to_string())),
            album: tag.and_then(|tag| tag.album().map(|value| value.to_string())),
            album_artist: Self::first_non_empty_string(&tagged_file, &[ItemKey::AlbumArtist]),
            year: tag
                .and_then(|tag| tag.date())
                .map(|date| i32::from(date.year))
                .filter(|&y| y > 0),
            track_no: tag.and_then(|tag| tag.track()),
            disc_no: tag.and_then(|tag| tag.disk()),
            duration_seconds: {
                let duration = properties.duration();
                let seconds = duration.as_secs_f64();
                if seconds > 0.0 { Some(seconds) } else { None }
            },
            genre: tag.and_then(|tag| tag.genre().map(|value| value.to_string())),
            bpm: Self::extract_bpm(&tagged_file),
            language: Self::first_non_empty_string(&tagged_file, &[ItemKey::Language]),
            grouping: Self::first_non_empty_string(
                &tagged_file,
                &[ItemKey::ContentGroup, ItemKey::AppleId3v2ContentGroup],
            ),
            comment: Self::first_non_empty_string(&tagged_file, &[ItemKey::Comment]),
            composer: Self::first_non_empty_string(&tagged_file, &[ItemKey::Composer]),
            lyricist: Self::first_non_empty_string(&tagged_file, &[ItemKey::Lyricist]),
            arranger: Self::first_non_empty_string(&tagged_file, &[ItemKey::Arranger]),
            compilation: Self::extract_compilation(&tagged_file),
            musicbrainz_track_id: Self::first_non_empty_string(
                &tagged_file,
                &[ItemKey::MusicBrainzRecordingId, ItemKey::MusicBrainzTrackId],
            ),
            isrc: Self::first_non_empty_string(&tagged_file, &[ItemKey::Isrc]),
            lyrics: lyrics.clone(),
            lyrics_source_kind: if lyrics.is_some() {
                LyricsSourceKind::Embedded
            } else {
                LyricsSourceKind::None
            },
            lyrics_format,
            embedded_artwork: tag.and_then(Self::embedded_artwork),
            format: Self::format_from_path(path),
            bitrate: properties.audio_bitrate(),
            sample_rate: properties.sample_rate(),
            bit_depth: properties.bit_depth().map(u32::from),
            channels: properties.channels().map(u32::from),
            acoustid_id,
            acoustid_fingerprint,
            embedded_tags,
            embedded_custom_fields,
        })
    }
}
