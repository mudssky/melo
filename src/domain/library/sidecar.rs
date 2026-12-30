use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use utoipa::ToSchema;

use crate::core::config::settings::AssetSaveStrategy;
use crate::core::db::connection::connect;
use crate::core::error::{MeloError, MeloResult};
use crate::domain::events::LibraryEvent;
use crate::domain::library::assets::{
    SidecarCoverScope, detect_lyrics_format, find_cover_match, find_sidecar_lyrics,
    find_sidecar_lyrics_path, move_file_to_trash, read_asset, write_file_atomic,
};
use crate::domain::library::lofty_reader::LoftyMetadataReader;
use crate::domain::library::lyrics::{parse_lyrics_timeline, timed_lines_to_json};
use crate::domain::library::metadata::{EmbeddedArtwork, MetadataReader};
use crate::domain::library::service::LibraryService;
use crate::domain::library::tag_writer::{EmbeddedTagPatch, write_embedded_tags_atomic};
use crate::domain::storage::{BlobKind, BlobStore};

/// 允许上传的单张封面最大字节数（10 MiB）。
const MAX_UPLOAD_COVER_BYTES: usize = 10 * 1024 * 1024;
/// 打包内嵌时读取本地旁置封面的最大字节数（16 MiB）。
const MAX_PACK_COVER_BYTES: u64 = 16 * 1024 * 1024;

/// 封面与歌词保存目标存储策略。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AssetSaveTarget {
    /// 写入音频文件内嵌标签（受只读保护严格拦截）。
    Embedded,
    /// 保存为与音频同目录的旁置 Sidecar 文件（默认；若曲库只读且开启回退，则自动落入本地覆盖层）。
    #[default]
    Sidecar,
    /// 显式保存至 Melo 本地数据目录覆盖层（零修改原曲库）。
    Overlay,
    /// 智能跟随当前来源：原为内嵌则写内嵌，原为外置则写外置，原为覆盖层则写覆盖层，为空时回落旁置 Sidecar（只读曲库安全回落本地覆盖层）。
    Follow,
}

impl AssetSaveTarget {
    /// 返回稳定字符串表示。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Embedded => "embedded",
            Self::Sidecar => "sidecar",
            Self::Overlay => "overlay",
            Self::Follow => "follow",
        }
    }
}

impl From<AssetSaveStrategy> for AssetSaveTarget {
    fn from(value: AssetSaveStrategy) -> Self {
        match value {
            AssetSaveStrategy::Sidecar => Self::Sidecar,
            AssetSaveStrategy::Embedded => Self::Embedded,
            AssetSaveStrategy::Follow => Self::Follow,
        }
    }
}

/// 保存旁置封面时的命名范围。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SaveCoverScope {
    /// 与单曲音频同名的专属封面（`<track_stem>.<ext>`）。
    #[default]
    Track,
    /// 专辑目录级封面（`cover.<ext>`）。
    Directory,
}

/// 保存单曲歌词/封面的领域入参（支持封面与歌词各自独立指定保存策略）。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct SaveSongAssetsInput {
    /// 通用目标存储模式：`embedded` / `sidecar` / `overlay` / `follow`（当 `lyrics_target` 或 `cover_target` 未单独指定时生效）。
    #[serde(default)]
    pub target: AssetSaveTarget,
    /// 可选单独指定歌词保存策略：`sidecar` / `embedded` / `overlay` / `follow`（优先于 `target`）。
    #[serde(default)]
    pub lyrics_target: Option<AssetSaveTarget>,
    /// 可选单独指定封面保存策略：`sidecar` / `embedded` / `overlay` / `follow`（优先于 `target`）。
    #[serde(default)]
    pub cover_target: Option<AssetSaveTarget>,
    /// 当目标为 `sidecar` 或 `follow` 且曲库根目录为只读时，是否自动回退到本地覆盖层（默认 `true`）。
    #[serde(default = "default_true")]
    pub allow_overlay_fallback: bool,
    /// 待保存的歌词正文（支持 LRC / TTML / YRC / QRC / ESLRC / 纯文本；`None` 表示不改动歌词）。
    #[serde(default)]
    pub lyrics: Option<String>,
    /// 可选歌词格式扩展名（如 `ttml` / `yrc` / `qrc` / `eslrc` / `lrc` / `txt`；留空按正文自动识别）。
    #[serde(default)]
    pub lyrics_format: Option<String>,
    /// 可选上传封面（支持纯 Base64 或 `data:image/...;base64,...` Data URL）。
    #[serde(default)]
    pub cover_base64: Option<String>,
    /// 可选封面 MIME（缺省按文件头魔数推断）。
    #[serde(default)]
    pub cover_mime: Option<String>,
    /// 保存为旁置封面时的范围：`track`（单曲同名）或 `directory`（目录 `cover.*`）。
    #[serde(default)]
    pub cover_scope: SaveCoverScope,
}

/// 保存单曲歌词/封面结果。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SaveSongAssetsResult {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 实际落盘位置汇总：`embedded` / `sidecar` / `overlay`（若封面与歌词落盘目标不同则为 `mixed`）。
    pub storage_mode: String,
    /// 是否触发了只读曲库到本地覆盖层的自动回退。
    pub used_overlay_fallback: bool,
    /// 是否更新了歌词。
    pub lyrics_updated: bool,
    /// 歌词实际落盘位置：`embedded` / `sidecar` / `overlay`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lyrics_storage_mode: Option<String>,
    /// 歌词是否触发了只读本地覆盖层回退。
    #[serde(default)]
    pub lyrics_used_overlay_fallback: bool,
    /// 歌词落盘路径（sidecar / overlay 时有值）。
    pub lyrics_path: Option<String>,
    /// 歌词规范格式。
    pub lyrics_format: Option<String>,
    /// 是否更新了封面。
    pub cover_updated: bool,
    /// 封面实际落盘位置：`embedded` / `sidecar` / `overlay`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_storage_mode: Option<String>,
    /// 封面是否触发了只读本地覆盖层回退。
    #[serde(default)]
    pub cover_used_overlay_fallback: bool,
    /// 封面落盘路径（sidecar / overlay 时有值）。
    pub cover_path: Option<String>,
}

/// 单首歌曲的旁置 Sidecar 打包候选项。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SidecarPackCandidate {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 歌曲标题。
    pub title: String,
    /// 艺人名。
    pub artist: Option<String>,
    /// 音频文件路径。
    pub audio_path: String,
    /// 该歌曲是否处于只读曲库（打包时将自动跳过保护）。
    pub read_only: bool,
    /// 发现的旁置歌词路径。
    pub lyrics_path: Option<String>,
    /// 发现的旁置歌词格式。
    pub lyrics_format: Option<String>,
    /// 音频本体是否已有内嵌歌词。
    pub has_embedded_lyrics: bool,
    /// 发现的旁置封面路径。
    pub cover_path: Option<String>,
    /// 发现的旁置封面范围（`track` 或 `directory`）。
    pub cover_scope: Option<String>,
    /// 音频本体是否已有内嵌封面。
    pub has_embedded_cover: bool,
}

/// 扫描曲库旁置 Sidecar 的预览结果。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SidecarPackPreview {
    /// 已检查的已索引曲目总数。
    pub total_songs_checked: usize,
    /// 命中任意旁置 Sidecar 的候选曲目数。
    pub candidate_count: usize,
    /// 包含旁置歌词的曲目数。
    pub lyrics_sidecar_count: usize,
    /// 包含旁置封面的曲目数。
    pub cover_sidecar_count: usize,
    /// 因只读保护无法直接打包内嵌的候选数。
    pub read_only_count: usize,
    /// 候选曲目明细。
    pub items: Vec<SidecarPackCandidate>,
}

/// 打包内嵌完成后对原旁置 Sidecar 文件的处置方式。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SidecarAfterPackAction {
    /// 保留原旁置文件不动（最稳妥，默认）。
    #[default]
    Keep,
    /// 打包校验通过后将原旁置文件安全移入系统回收站（共享目录封面仅在无剩余曲目依赖时移入）。
    Trash,
}

/// 一键将旁置 Sidecar 打包内嵌进音频本体的请求入参。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PackSidecarsInput {
    /// 指定打包的歌曲 ID 列表；留空时处理扫描到的全部可写候选曲目。
    #[serde(default)]
    pub song_ids: Option<Vec<i64>>,
    /// 可选曲库根目录过滤。
    #[serde(default)]
    pub root_id: Option<i64>,
    /// 是否将旁置歌词内嵌进音频（默认 `true`）。
    #[serde(default = "default_true")]
    pub pack_lyrics: bool,
    /// 是否将旁置封面内嵌进音频（默认 `true`）。
    #[serde(default = "default_true")]
    pub pack_cover: bool,
    /// 若音频本体已存在内嵌歌词/封面，是否允许覆盖（默认 `false`，跳过已有字段）。
    #[serde(default)]
    pub overwrite_embedded: bool,
    /// 打包成功后的原旁置文件处理策略（`keep` 或 `trash`）。
    #[serde(default)]
    pub after_pack: SidecarAfterPackAction,
    /// 仅演练预览待内嵌计划，不修改任何音频文件、旁置文件或数据库（默认 `false`）。
    #[serde(default)]
    pub dry_run: bool,
}

impl Default for PackSidecarsInput {
    fn default() -> Self {
        Self {
            song_ids: None,
            root_id: None,
            pack_lyrics: true,
            pack_cover: true,
            overwrite_embedded: false,
            after_pack: SidecarAfterPackAction::Keep,
            dry_run: false,
        }
    }
}

/// 单首歌曲的打包执行明细。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PackSidecarItemResult {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 歌曲标题。
    pub title: String,
    /// 执行状态：`packed` / `would_pack` / `skipped_read_only` / `skipped_existing` / `error`。
    pub status: String,
    /// 本次是否内嵌了（或计划内嵌）歌词。
    pub embedded_lyrics: bool,
    /// 本次是否内嵌了（或计划内嵌）封面。
    pub embedded_cover: bool,
    /// 本次移入（或计划移入）回收站的旁置文件路径列表。
    pub trashed_paths: Vec<String>,
    /// 附加说明或错误信息。
    pub message: Option<String>,
}

/// 一键打包旁置 Sidecar 的汇总结果。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PackSidecarsResult {
    /// 本次是否为 `--dry-run` 只读预览模式。
    #[serde(default)]
    pub dry_run: bool,
    /// 成功内嵌写回的曲目数（`dry_run` 时为计划内嵌的曲目数）。
    pub packed_songs: usize,
    /// 本次成功内嵌歌词的曲目数。
    pub embedded_lyrics_count: usize,
    /// 本次成功内嵌封面的曲目数。
    pub embedded_cover_count: usize,
    /// 成功安全移入系统回收站的旁置文件数。
    pub trashed_files: usize,
    /// 因只读保护跳过的曲目数。
    pub skipped_read_only: usize,
    /// 因音频本体已有内嵌内容且未开启覆盖而跳过的曲目数。
    pub skipped_existing: usize,
    /// 失败的曲目数。
    pub error_count: usize,
    /// 保留未移入回收站的共享目录封面路径（同目录仍有其他曲目依赖）。
    pub kept_shared_covers: Vec<String>,
    /// 逐曲目执行明细。
    pub items: Vec<PackSidecarItemResult>,
}

fn default_true() -> bool {
    true
}

/// 解码 Base64 / Data URL 图片并按文件头魔数校验真实格式，返回 `(原始字节, MIME, 规范扩展名)`。
///
/// # 参数
/// - `raw_b64`：Base64 字符串或 `data:image/...;base64,...`
/// - `mime_hint`：可选 MIME 提示
///
/// # 返回值
/// - `MeloResult<(Vec<u8>, String, &'static str)>`：解码后的图片字节、MIME 与扩展名
pub fn decode_cover_base64(
    raw_b64: &str,
    mime_hint: Option<&str>,
) -> MeloResult<(Vec<u8>, String, &'static str)> {
    let trimmed = raw_b64.trim();
    if trimmed.is_empty() {
        return Err(MeloError::Message("empty_cover_payload".into()));
    }
    let payload = if let Some(rest) = trimmed.strip_prefix("data:") {
        let Some((_meta, data)) = rest.split_once(";base64,") else {
            return Err(MeloError::Message("invalid_cover_data_url".into()));
        };
        data.trim()
    } else {
        trimmed
    };
    let clean: String = payload.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(clean.as_bytes())
        .map_err(|err| MeloError::Message(format!("invalid_cover_base64: {err}")))?;
    if bytes.is_empty() {
        return Err(MeloError::Message("empty_cover_payload".into()));
    }
    if bytes.len() > MAX_UPLOAD_COVER_BYTES {
        return Err(MeloError::Message("cover_too_large".into()));
    }
    let (mime, ext) = sniff_image_format(&bytes, mime_hint)
        .ok_or_else(|| MeloError::Message("unsupported_cover_image_format".into()))?;
    Ok((bytes, mime.to_string(), ext))
}

/// 根据图片文件头魔数识别真实 MIME 与推荐扩展名。
fn sniff_image_format(
    bytes: &[u8],
    mime_hint: Option<&str>,
) -> Option<(&'static str, &'static str)> {
    if bytes.len() >= 3 && bytes[..3] == [0xFF, 0xD8, 0xFF] {
        return Some(("image/jpeg", "jpg"));
    }
    if bytes.len() >= 8 && bytes[..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        return Some(("image/png", "png"));
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(("image/webp", "webp"));
    }
    if bytes.len() >= 6 && (&bytes[..6] == b"GIF87a" || &bytes[..6] == b"GIF89a") {
        return Some(("image/gif", "gif"));
    }
    if let Some(hint) = mime_hint.map(|s| s.trim().to_ascii_lowercase()) {
        return match hint.as_str() {
            "image/jpeg" | "image/jpg" => Some(("image/jpeg", "jpg")),
            "image/png" => Some(("image/png", "png")),
            "image/webp" => Some(("image/webp", "webp")),
            _ => None,
        };
    }
    None
}

/// 解析后的最终资产落盘目标。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResolvedAssetTarget {
    Embedded,
    Sidecar,
    Overlay,
}

impl ResolvedAssetTarget {
    fn as_str(self) -> &'static str {
        match self {
            Self::Embedded => "embedded",
            Self::Sidecar => "sidecar",
            Self::Overlay => "overlay",
        }
    }
}

/// 按策略与当前资产来源解析单类资产（歌词或封面）的最终落盘目标。
fn resolve_single_asset_target(
    requested: AssetSaveTarget,
    current_source_kind: Option<&str>,
    is_writable: bool,
    allow_overlay_fallback: bool,
) -> MeloResult<(ResolvedAssetTarget, bool)> {
    match requested {
        AssetSaveTarget::Overlay => Ok((ResolvedAssetTarget::Overlay, false)),
        AssetSaveTarget::Embedded => {
            if is_writable {
                Ok((ResolvedAssetTarget::Embedded, false))
            } else {
                Err(MeloError::LibraryReadOnly)
            }
        }
        AssetSaveTarget::Sidecar => {
            if is_writable {
                Ok((ResolvedAssetTarget::Sidecar, false))
            } else if allow_overlay_fallback {
                Ok((ResolvedAssetTarget::Overlay, true))
            } else {
                Err(MeloError::LibraryReadOnly)
            }
        }
        AssetSaveTarget::Follow => {
            let preferred = match current_source_kind.map(str::trim) {
                Some("embedded") => ResolvedAssetTarget::Embedded,
                Some("sidecar") => ResolvedAssetTarget::Sidecar,
                Some("overlay") => ResolvedAssetTarget::Overlay,
                _ => ResolvedAssetTarget::Sidecar,
            };
            if preferred == ResolvedAssetTarget::Overlay {
                Ok((ResolvedAssetTarget::Overlay, false))
            } else if is_writable {
                Ok((preferred, false))
            } else if allow_overlay_fallback {
                Ok((ResolvedAssetTarget::Overlay, true))
            } else {
                Err(MeloError::LibraryReadOnly)
            }
        }
    }
}

/// 保存单曲的歌词和/或封面（支持封面与歌词各自独立策略：`sidecar` / `embedded` / `follow` / `overlay`）。
///
/// # 参数
/// - `library`：媒体库服务实例
/// - `song_id`：目标歌曲 ID
/// - `input`：保存目标、歌词正文与封面载荷
///
/// # 返回值
/// - `MeloResult<SaveSongAssetsResult>`：落盘位置与更新结果摘要
pub async fn save_song_assets(
    library: &LibraryService,
    song_id: i64,
    input: SaveSongAssetsInput,
) -> MeloResult<SaveSongAssetsResult> {
    let normalized_lyrics = input.lyrics.as_deref().and_then(|raw| {
        let cleaned = raw.trim_start_matches('\u{feff}').trim();
        (!cleaned.is_empty()).then(|| cleaned.to_string())
    });
    let decoded_cover = match input.cover_base64.as_deref() {
        Some(raw) if !raw.trim().is_empty() => {
            Some(decode_cover_base64(raw, input.cover_mime.as_deref())?)
        }
        _ => None,
    };

    if normalized_lyrics.is_none() && decoded_cover.is_none() {
        return Err(MeloError::Message("nothing_to_save".into()));
    }

    let record = library
        .repository()
        .track_content(song_id)
        .await?
        .ok_or(MeloError::SongNotFound(song_id))?;
    let audio_path = PathBuf::from(&record.path);
    let is_writable = library.check_writable(&audio_path).await.is_ok();

    let requested_lyrics_target = input.lyrics_target.unwrap_or(input.target);
    let requested_cover_target = input.cover_target.unwrap_or(input.target);

    let lyrics_resolved = if normalized_lyrics.is_some() {
        Some(resolve_single_asset_target(
            requested_lyrics_target,
            Some(record.lyrics_source_kind.as_str()),
            is_writable,
            input.allow_overlay_fallback,
        )?)
    } else {
        None
    };

    let cover_resolved = if decoded_cover.is_some() {
        let current_artwork_source = library
            .artwork_for_song(song_id)
            .await?
            .map(|art| art.source_kind);
        Some(resolve_single_asset_target(
            requested_cover_target,
            current_artwork_source.as_deref(),
            is_writable,
            input.allow_overlay_fallback,
        )?)
    } else {
        None
    };

    let blob_store = BlobStore::from_settings(library.settings());

    let mut lyrics_path_out: Option<String> = None;
    let mut lyrics_format_out: Option<String> = None;
    let mut cover_path_out: Option<String> = None;
    let mut emitted_event = false;

    // 1. 若歌词或封面任一项解析为 Embedded，合并为单次原子写回，减少音频大文件重写次数。
    let embed_lyrics = matches!(lyrics_resolved, Some((ResolvedAssetTarget::Embedded, _)));
    let embed_cover = matches!(cover_resolved, Some((ResolvedAssetTarget::Embedded, _)));
    if embed_lyrics || embed_cover {
        let patch = EmbeddedTagPatch {
            lyrics: if embed_lyrics {
                normalized_lyrics.clone()
            } else {
                None
            },
            cover: if embed_cover {
                decoded_cover
                    .as_ref()
                    .map(|(bytes, mime, _)| EmbeddedArtwork {
                        mime: Some(mime.clone()),
                        bytes: bytes.clone(),
                    })
            } else {
                None
            },
            ..Default::default()
        };
        // 若用户写入音频本体，清除对应资产的旧覆盖层标记以便新版本立即生效
        if embed_lyrics {
            let pool = connect(library.settings()).await?;
            sqlx::query(
                "UPDATE songs SET lyrics_source_kind = 'embedded', lyrics_source_path = NULL
                 WHERE id = ? AND lyrics_source_kind = 'overlay'",
            )
            .bind(song_id)
            .execute(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
            blob_store
                .clear_song_overlay(song_id, Some("lyrics"))
                .await?;
            lyrics_format_out = normalized_lyrics
                .as_deref()
                .map(|raw| detect_lyrics_format(raw, input.lyrics_format.as_deref()));
        }
        if embed_cover {
            library
                .repository()
                .clear_song_artwork_overlay_ref(song_id)
                .await?;
            blob_store
                .clear_song_overlay(song_id, Some("artwork"))
                .await?;
        }
        let _verified = library.update_embedded_tags(song_id, &patch).await?;
        emitted_event = true;
    }

    // 2. 若歌词或封面任一项解析为 Sidecar，持路径锁统一写入旁置文件并重索引一次。
    let sidecar_lyrics = matches!(lyrics_resolved, Some((ResolvedAssetTarget::Sidecar, _)));
    let sidecar_cover = matches!(cover_resolved, Some((ResolvedAssetTarget::Sidecar, _)));
    if sidecar_lyrics || sidecar_cover {
        let _guard = library.lock_path(&audio_path).await?;
        library.check_writable(&audio_path).await?;
        let stem = audio_path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or_else(|| MeloError::Message("invalid_audio_filename".into()))?
            .to_string();
        let dir = audio_path
            .parent()
            .ok_or_else(|| MeloError::Message("invalid_audio_parent".into()))?
            .to_path_buf();

        if sidecar_lyrics && let Some(ref text) = normalized_lyrics {
            let fmt = detect_lyrics_format(text, input.lyrics_format.as_deref());
            let target = dir.join(format!("{stem}.{fmt}"));
            let bytes = text.as_bytes().to_vec();
            let write_target = target.clone();
            tokio::task::spawn_blocking(move || write_file_atomic(&write_target, &bytes))
                .await
                .map_err(|err| MeloError::Message(err.to_string()))??;
            let pool = connect(library.settings()).await?;
            sqlx::query(
                "UPDATE songs SET lyrics_source_kind = 'sidecar'
                 WHERE id = ? AND lyrics_source_kind = 'overlay'",
            )
            .bind(song_id)
            .execute(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
            blob_store
                .clear_song_overlay(song_id, Some("lyrics"))
                .await?;
            lyrics_path_out = Some(target.to_string_lossy().into_owned());
            lyrics_format_out = Some(fmt);
        }

        if sidecar_cover && let Some((ref bytes, _, ext)) = decoded_cover {
            let file_name = match input.cover_scope {
                SaveCoverScope::Track => format!("{stem}.{ext}"),
                SaveCoverScope::Directory => format!("cover.{ext}"),
            };
            let target = dir.join(file_name);
            let payload = bytes.clone();
            let write_target = target.clone();
            tokio::task::spawn_blocking(move || write_file_atomic(&write_target, &payload))
                .await
                .map_err(|err| MeloError::Message(err.to_string()))??;
            library
                .repository()
                .clear_song_artwork_overlay_ref(song_id)
                .await?;
            blob_store
                .clear_song_overlay(song_id, Some("artwork"))
                .await?;
            cover_path_out = Some(target.to_string_lossy().into_owned());
        }

        library.reindex_locked(&audio_path).await?;
        library.emit_event(LibraryEvent::SongUpdated { song_id });
        emitted_event = true;
    }

    // 3. 若歌词或封面任一项解析为 Overlay，安全写入 OpenDAL BlobStore 与 SQLite 覆盖层。
    let overlay_lyrics = matches!(lyrics_resolved, Some((ResolvedAssetTarget::Overlay, _)));
    let overlay_cover = matches!(cover_resolved, Some((ResolvedAssetTarget::Overlay, _)));
    if overlay_lyrics && let Some(ref text) = normalized_lyrics {
        let fmt = detect_lyrics_format(text, input.lyrics_format.as_deref());
        let mime = if fmt == "ttml" {
            "application/ttml+xml"
        } else {
            "text/plain; charset=utf-8"
        };
        let blob = blob_store
            .put_blob(BlobKind::LyricsOverlay, mime, text.as_bytes())
            .await?;
        blob_store
            .upsert_song_overlay(song_id, "lyrics", &blob.sha256, Some(&fmt))
            .await?;

        let timed = parse_lyrics_timeline(text);
        let timed_json = if timed.is_empty() {
            None
        } else {
            timed_lines_to_json(&timed).ok()
        };
        let blob_uri = format!("blob://{}", blob.sha256);
        library
            .repository()
            .update_song_lyrics(
                song_id,
                Some(text.clone()),
                "overlay",
                Some(blob_uri.clone()),
                Some(fmt.clone()),
                timed_json,
            )
            .await?;
        lyrics_path_out = Some(blob_uri);
        lyrics_format_out = Some(fmt);
    }

    if overlay_cover && let Some((bytes, mime, _ext)) = decoded_cover {
        let blob = blob_store
            .put_blob(BlobKind::ArtworkOverlay, &mime, &bytes)
            .await?;
        blob_store
            .upsert_song_overlay(song_id, "artwork", &blob.sha256, None)
            .await?;
        let art_ref = library
            .repository()
            .set_song_artwork_blob_overlay(song_id, &blob.sha256, bytes)
            .await?;
        cover_path_out = art_ref.source_path;
    }

    if (overlay_lyrics || overlay_cover) && !emitted_event {
        library.emit_event(LibraryEvent::SongUpdated { song_id });
    }

    let lyrics_storage_mode = lyrics_resolved.map(|(t, _)| t.as_str().to_string());
    let cover_storage_mode = cover_resolved.map(|(t, _)| t.as_str().to_string());
    let lyrics_used_overlay_fallback = lyrics_resolved.is_some_and(|(_, fb)| fb);
    let cover_used_overlay_fallback = cover_resolved.is_some_and(|(_, fb)| fb);
    let storage_mode = match (
        lyrics_resolved.map(|(t, _)| t),
        cover_resolved.map(|(t, _)| t),
    ) {
        (Some(a), Some(b)) if a == b => a.as_str().to_string(),
        (Some(_), Some(_)) => "mixed".to_string(),
        (Some(a), None) => a.as_str().to_string(),
        (None, Some(b)) => b.as_str().to_string(),
        (None, None) => AssetSaveTarget::Sidecar.as_str().to_string(),
    };

    Ok(SaveSongAssetsResult {
        song_id,
        storage_mode,
        used_overlay_fallback: lyrics_used_overlay_fallback || cover_used_overlay_fallback,
        lyrics_updated: lyrics_resolved.is_some(),
        lyrics_storage_mode,
        lyrics_used_overlay_fallback,
        lyrics_path: lyrics_path_out,
        lyrics_format: lyrics_format_out,
        cover_updated: cover_resolved.is_some(),
        cover_storage_mode,
        cover_used_overlay_fallback,
        cover_path: cover_path_out,
    })
}

/// 已索引曲目查询轻量行（供 Sidecar 扫描与打包使用）。
#[derive(Debug, Clone)]
struct IndexedSongRow {
    id: i64,
    title: String,
    artist: Option<String>,
    path: String,
}

async fn load_indexed_songs(
    library: &LibraryService,
    root_id: Option<i64>,
    song_ids: Option<&[i64]>,
    limit: usize,
) -> MeloResult<Vec<IndexedSongRow>> {
    let pool = connect(library.settings()).await?;
    let mut rows = if let Some(rid) = root_id {
        sqlx::query(
            "SELECT s.id, s.title, a.name AS artist, s.path
             FROM songs s
             LEFT JOIN artists a ON a.id = s.artist_id
             WHERE s.root_id = ?
             ORDER BY s.id ASC
             LIMIT ?",
        )
        .bind(rid)
        .bind(limit as i64)
        .fetch_all(&pool)
        .await
    } else {
        sqlx::query(
            "SELECT s.id, s.title, a.name AS artist, s.path
             FROM songs s
             LEFT JOIN artists a ON a.id = s.artist_id
             ORDER BY s.id ASC
             LIMIT ?",
        )
        .bind(limit as i64)
        .fetch_all(&pool)
        .await
    }
    .map_err(|err| MeloError::Message(err.to_string()))?
    .into_iter()
    .map(|row| -> Result<IndexedSongRow, sqlx::Error> {
        Ok(IndexedSongRow {
            id: row.try_get("id")?,
            title: row.try_get("title")?,
            artist: row.try_get("artist")?,
            path: row.try_get("path")?,
        })
    })
    .collect::<Result<Vec<_>, _>>()
    .map_err(|err| MeloError::Message(err.to_string()))?;

    if let Some(filter_ids) = song_ids
        && !filter_ids.is_empty()
    {
        let id_set: BTreeSet<i64> = filter_ids.iter().copied().collect();
        rows.retain(|row| id_set.contains(&row.id));
    }

    Ok(rows)
}

/// 扫描曲库中存在旁置歌词或旁置封面的曲目清单，供用户预览后一键打包内嵌进音频本体。
///
/// # 参数
/// - `library`：媒体库服务实例
/// - `root_id`：可选曲库根目录 ID 过滤
/// - `limit`：最多扫描的已索引曲目数上限（默认 `5000`）
///
/// # 返回值
/// - `MeloResult<SidecarPackPreview>`：旁置资源预览清单与统计汇总
pub async fn scan_sidecar_pack_candidates(
    library: &LibraryService,
    root_id: Option<i64>,
    limit: Option<usize>,
) -> MeloResult<SidecarPackPreview> {
    let max_rows = limit.unwrap_or(5000).clamp(1, 20_000);
    let songs = load_indexed_songs(library, root_id, None, max_rows).await?;
    let total_songs_checked = songs.len();

    // 预判每个曲目路径的只读状态（复用已有只读根校验规则）
    let mut read_only_map = Vec::with_capacity(songs.len());
    for song in &songs {
        let is_ro = library.check_writable(Path::new(&song.path)).await.is_err();
        read_only_map.push(is_ro);
    }

    let items = tokio::task::spawn_blocking(move || {
        let mut candidates = Vec::new();
        for (song, read_only) in songs.into_iter().zip(read_only_map) {
            let audio_path = Path::new(&song.path);
            if !audio_path.is_file() {
                continue;
            }
            let lyrics_hit = find_sidecar_lyrics_path(audio_path);
            let cover_hit = find_cover_match(audio_path);
            if lyrics_hit.is_none() && cover_hit.is_none() {
                continue;
            }
            // 仅对真正存在 sidecar 的曲目探测内嵌标签状态，避免无谓的磁盘 I/O。
            let (has_embedded_lyrics, has_embedded_cover) =
                match LoftyMetadataReader.read(audio_path) {
                    Ok(meta) => (
                        meta.lyrics.as_deref().is_some_and(|t| !t.trim().is_empty()),
                        meta.embedded_artwork.is_some(),
                    ),
                    Err(_) => (false, false),
                };

            candidates.push(SidecarPackCandidate {
                song_id: song.id,
                title: song.title,
                artist: song.artist,
                audio_path: song.path,
                read_only,
                lyrics_path: lyrics_hit
                    .as_ref()
                    .map(|(p, _)| p.to_string_lossy().into_owned()),
                lyrics_format: lyrics_hit.map(|(_, fmt)| fmt),
                has_embedded_lyrics,
                cover_path: cover_hit
                    .as_ref()
                    .map(|m| m.path.to_string_lossy().into_owned()),
                cover_scope: cover_hit.map(|m| m.scope.as_str().to_string()),
                has_embedded_cover,
            });
        }
        candidates
    })
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    let candidate_count = items.len();
    let lyrics_sidecar_count = items.iter().filter(|i| i.lyrics_path.is_some()).count();
    let cover_sidecar_count = items.iter().filter(|i| i.cover_path.is_some()).count();
    let read_only_count = items.iter().filter(|i| i.read_only).count();

    Ok(SidecarPackPreview {
        total_songs_checked,
        candidate_count,
        lyrics_sidecar_count,
        cover_sidecar_count,
        read_only_count,
        items,
    })
}

/// 一键将指定（或全部可写）曲目的旁置歌词与封面原子打包内嵌进音频本体，
/// 并按需将已内嵌的原旁置文件安全移入系统回收站（共享目录封面自动保护）。
///
/// # 参数
/// - `library`：媒体库服务实例
/// - `input`：打包选项与目标曲目范围
///
/// # 返回值
/// - `MeloResult<PackSidecarsResult>`：批量打包统计与逐曲目执行明细
pub async fn pack_sidecars_into_audio(
    library: &LibraryService,
    input: PackSidecarsInput,
) -> MeloResult<PackSidecarsResult> {
    if !input.pack_lyrics && !input.pack_cover {
        return Err(MeloError::Message("nothing_selected_to_pack".into()));
    }

    let songs =
        load_indexed_songs(library, input.root_id, input.song_ids.as_deref(), 10_000).await?;

    let mut packed_songs = 0usize;
    let mut embedded_lyrics_count = 0usize;
    let mut embedded_cover_count = 0usize;
    let mut trashed_files = 0usize;
    let mut skipped_read_only = 0usize;
    let mut skipped_existing = 0usize;
    let mut error_count = 0usize;
    let mut items = Vec::new();
    // 记录已成功内嵌（或计划内嵌）的目录级共享封面，待整批处理完后再检查同目录是否仍有其他曲目依赖。
    let mut pending_dir_covers: BTreeMap<PathBuf, Vec<usize>> = BTreeMap::new();
    let mut planned_embedded_cover_paths: BTreeSet<PathBuf> = BTreeSet::new();

    for song in songs {
        let audio_path = PathBuf::from(&song.path);
        let lyrics_hit = if input.pack_lyrics {
            find_sidecar_lyrics(&audio_path)
        } else {
            None
        };
        let cover_hit = if input.pack_cover {
            find_cover_match(&audio_path)
        } else {
            None
        };

        if lyrics_hit.is_none() && cover_hit.is_none() {
            continue;
        }

        if library.check_writable(&audio_path).await.is_err() {
            skipped_read_only += 1;
            items.push(PackSidecarItemResult {
                song_id: song.id,
                title: song.title,
                status: "skipped_read_only".to_string(),
                embedded_lyrics: false,
                embedded_cover: false,
                trashed_paths: Vec::new(),
                message: Some("曲库开启了只读保护，已安全跳过".to_string()),
            });
            continue;
        }

        if input.dry_run {
            let target_path = audio_path.clone();
            let lyrics_opt = lyrics_hit.clone();
            let cover_opt = cover_hit.clone();
            let overwrite = input.overwrite_embedded;
            let preview_step = tokio::task::spawn_blocking(move || -> MeloResult<(bool, bool)> {
                let existing = LoftyMetadataReader.read(&target_path)?;
                let has_lyrics = existing
                    .lyrics
                    .as_deref()
                    .is_some_and(|t| !t.trim().is_empty());
                let has_cover = existing.embedded_artwork.is_some();
                let will_embed_lyrics = lyrics_opt.is_some() && (overwrite || !has_lyrics);
                let will_embed_cover = cover_opt.is_some() && (overwrite || !has_cover);
                Ok((will_embed_lyrics, will_embed_cover))
            })
            .await;

            match preview_step {
                Ok(Ok((will_lyrics, will_cover))) => {
                    if !will_lyrics && !will_cover {
                        skipped_existing += 1;
                        items.push(PackSidecarItemResult {
                            song_id: song.id,
                            title: song.title,
                            status: "skipped_existing".to_string(),
                            embedded_lyrics: false,
                            embedded_cover: false,
                            trashed_paths: Vec::new(),
                            message: Some("音频本体已有内嵌资源且未开启覆盖".to_string()),
                        });
                        continue;
                    }

                    let mut trashed_paths = Vec::new();
                    if input.after_pack == SidecarAfterPackAction::Trash {
                        if will_lyrics && let Some((ref lyr_path, _, _)) = lyrics_hit {
                            trashed_files += 1;
                            trashed_paths.push(lyr_path.clone());
                        }
                        if will_cover && let Some(ref matched_cover) = cover_hit {
                            match matched_cover.scope {
                                SidecarCoverScope::Track => {
                                    trashed_files += 1;
                                    trashed_paths
                                        .push(matched_cover.path.to_string_lossy().into_owned());
                                }
                                SidecarCoverScope::Directory => {
                                    planned_embedded_cover_paths.insert(audio_path.clone());
                                    pending_dir_covers
                                        .entry(matched_cover.path.clone())
                                        .or_default()
                                        .push(items.len());
                                }
                            }
                        }
                    }

                    packed_songs += 1;
                    if will_lyrics {
                        embedded_lyrics_count += 1;
                    }
                    if will_cover {
                        embedded_cover_count += 1;
                    }
                    items.push(PackSidecarItemResult {
                        song_id: song.id,
                        title: song.title,
                        status: "would_pack".to_string(),
                        embedded_lyrics: will_lyrics,
                        embedded_cover: will_cover,
                        trashed_paths,
                        message: Some("演练预览：未修改磁盘文件或回收站".to_string()),
                    });
                }
                Ok(Err(err)) => {
                    error_count += 1;
                    items.push(PackSidecarItemResult {
                        song_id: song.id,
                        title: song.title,
                        status: "error".to_string(),
                        embedded_lyrics: false,
                        embedded_cover: false,
                        trashed_paths: Vec::new(),
                        message: Some(err.to_string()),
                    });
                }
                Err(join_err) => {
                    error_count += 1;
                    items.push(PackSidecarItemResult {
                        song_id: song.id,
                        title: song.title,
                        status: "error".to_string(),
                        embedded_lyrics: false,
                        embedded_cover: false,
                        trashed_paths: Vec::new(),
                        message: Some(format!("pack_preview_join_failed: {join_err}")),
                    });
                }
            }
            continue;
        }

        let guard = match library.lock_path(&audio_path).await {
            Ok(g) => g,
            Err(err) => {
                error_count += 1;
                items.push(PackSidecarItemResult {
                    song_id: song.id,
                    title: song.title,
                    status: "error".to_string(),
                    embedded_lyrics: false,
                    embedded_cover: false,
                    trashed_paths: Vec::new(),
                    message: Some(err.to_string()),
                });
                continue;
            }
        };

        let target_path = audio_path.clone();
        let lyrics_opt = lyrics_hit.clone();
        let cover_opt = cover_hit.clone();
        let overwrite = input.overwrite_embedded;

        let step = tokio::task::spawn_blocking(move || -> MeloResult<(bool, bool, _)> {
            let existing = LoftyMetadataReader.read(&target_path)?;
            let has_lyrics = existing
                .lyrics
                .as_deref()
                .is_some_and(|t| !t.trim().is_empty());
            let has_cover = existing.embedded_artwork.is_some();

            let mut patch = EmbeddedTagPatch::default();
            let mut will_embed_lyrics = false;
            let mut will_embed_cover = false;

            if let Some((_, ref text, _)) = lyrics_opt
                && (overwrite || !has_lyrics)
            {
                patch.lyrics = Some(text.clone());
                will_embed_lyrics = true;
            }
            if let Some(ref matched_cover) = cover_opt
                && (overwrite || !has_cover)
            {
                let bytes = read_asset(&matched_cover.path, MAX_PACK_COVER_BYTES)?;
                let mime = sniff_image_format(&bytes, None).map(|(m, _)| m.to_string());
                patch.cover = Some(EmbeddedArtwork { mime, bytes });
                will_embed_cover = true;
            }

            if !will_embed_lyrics && !will_embed_cover {
                return Ok((false, false, guard));
            }

            let _verified = write_embedded_tags_atomic(&target_path, &patch, false)?;
            Ok((will_embed_lyrics, will_embed_cover, guard))
        })
        .await;

        match step {
            Ok(Ok((did_lyrics, did_cover, _guard))) => {
                if !did_lyrics && !did_cover {
                    skipped_existing += 1;
                    items.push(PackSidecarItemResult {
                        song_id: song.id,
                        title: song.title,
                        status: "skipped_existing".to_string(),
                        embedded_lyrics: false,
                        embedded_cover: false,
                        trashed_paths: Vec::new(),
                        message: Some("音频本体已有内嵌资源且未开启覆盖".to_string()),
                    });
                    continue;
                }

                let mut trashed_paths = Vec::new();
                if input.after_pack == SidecarAfterPackAction::Trash {
                    if did_lyrics && let Some((ref lyr_path, _, _)) = lyrics_hit {
                        let p = PathBuf::from(lyr_path);
                        if p.is_file()
                            && tokio::task::spawn_blocking({
                                let p = p.clone();
                                move || move_file_to_trash(&p)
                            })
                            .await
                            .is_ok_and(|r| r.is_ok())
                        {
                            trashed_files += 1;
                            trashed_paths.push(lyr_path.clone());
                        }
                    }
                    if did_cover && let Some(ref matched_cover) = cover_hit {
                        match matched_cover.scope {
                            SidecarCoverScope::Track => {
                                let p = matched_cover.path.clone();
                                if p.is_file()
                                    && tokio::task::spawn_blocking({
                                        let p = p.clone();
                                        move || move_file_to_trash(&p)
                                    })
                                    .await
                                    .is_ok_and(|r| r.is_ok())
                                {
                                    trashed_files += 1;
                                    trashed_paths
                                        .push(matched_cover.path.to_string_lossy().into_owned());
                                }
                            }
                            SidecarCoverScope::Directory => {
                                pending_dir_covers
                                    .entry(matched_cover.path.clone())
                                    .or_default()
                                    .push(items.len());
                            }
                        }
                    }
                }

                if let Err(err) = library.reindex_locked(&audio_path).await {
                    error_count += 1;
                    items.push(PackSidecarItemResult {
                        song_id: song.id,
                        title: song.title,
                        status: "error".to_string(),
                        embedded_lyrics: did_lyrics,
                        embedded_cover: did_cover,
                        trashed_paths,
                        message: Some(format!("写回成功但刷新索引失败: {err}")),
                    });
                    continue;
                }

                library.emit_event(LibraryEvent::SongUpdated { song_id: song.id });
                packed_songs += 1;
                if did_lyrics {
                    embedded_lyrics_count += 1;
                }
                if did_cover {
                    embedded_cover_count += 1;
                }

                items.push(PackSidecarItemResult {
                    song_id: song.id,
                    title: song.title,
                    status: "packed".to_string(),
                    embedded_lyrics: did_lyrics,
                    embedded_cover: did_cover,
                    trashed_paths,
                    message: None,
                });
            }
            Ok(Err(err)) => {
                error_count += 1;
                items.push(PackSidecarItemResult {
                    song_id: song.id,
                    title: song.title,
                    status: "error".to_string(),
                    embedded_lyrics: false,
                    embedded_cover: false,
                    trashed_paths: Vec::new(),
                    message: Some(err.to_string()),
                });
            }
            Err(join_err) => {
                error_count += 1;
                items.push(PackSidecarItemResult {
                    song_id: song.id,
                    title: song.title,
                    status: "error".to_string(),
                    embedded_lyrics: false,
                    embedded_cover: false,
                    trashed_paths: Vec::new(),
                    message: Some(format!("pack_join_failed: {join_err}")),
                });
            }
        }
    }

    // 安全处理共享目录封面：仅当同目录下所有已索引音频都已具备内嵌封面时才移入回收站。
    let mut kept_shared_covers = Vec::new();
    if input.after_pack == SidecarAfterPackAction::Trash && !pending_dir_covers.is_empty() {
        let all_songs = load_indexed_songs(library, None, None, 50_000).await?;
        for (dir_cover_path, item_indices) in pending_dir_covers {
            let Some(parent_dir) = dir_cover_path.parent() else {
                continue;
            };
            let sibling_paths: Vec<PathBuf> = all_songs
                .iter()
                .map(|s| PathBuf::from(&s.path))
                .filter(|p| p.parent() == Some(parent_dir) && p.is_file())
                .collect();

            let planned_set = planned_embedded_cover_paths.clone();
            let all_have_embedded = tokio::task::spawn_blocking(move || {
                sibling_paths.iter().all(|p| {
                    planned_set.contains(p)
                        || LoftyMetadataReader
                            .read(p)
                            .is_ok_and(|meta| meta.embedded_artwork.is_some())
                })
            })
            .await
            .unwrap_or(false);

            if all_have_embedded {
                if input.dry_run {
                    trashed_files += 1;
                    let path_str = dir_cover_path.to_string_lossy().into_owned();
                    if let Some(&first_idx) = item_indices.first()
                        && let Some(entry) = items.get_mut(first_idx)
                    {
                        entry.trashed_paths.push(path_str);
                    }
                    continue;
                }
                let trash_target = dir_cover_path.clone();
                if tokio::task::spawn_blocking(move || move_file_to_trash(&trash_target))
                    .await
                    .is_ok_and(|r| r.is_ok())
                {
                    trashed_files += 1;
                    let path_str = dir_cover_path.to_string_lossy().into_owned();
                    if let Some(&first_idx) = item_indices.first()
                        && let Some(entry) = items.get_mut(first_idx)
                    {
                        entry.trashed_paths.push(path_str);
                    }
                    // 重新刷新该目录下曲目的封面引用，使其指向刚刚内嵌成功的音频本体封面。
                    for sibling in all_songs
                        .iter()
                        .filter(|s| Path::new(&s.path).parent() == Some(parent_dir))
                    {
                        let p = Path::new(&sibling.path);
                        if let Ok(_g) = library.lock_path(p).await {
                            let _ = library.reindex_locked(p).await;
                        }
                    }
                }
            } else {
                kept_shared_covers.push(dir_cover_path.to_string_lossy().into_owned());
            }
        }
    }

    Ok(PackSidecarsResult {
        dry_run: input.dry_run,
        packed_songs,
        embedded_lyrics_count,
        embedded_cover_count,
        trashed_files,
        skipped_read_only,
        skipped_existing,
        error_count,
        kept_shared_covers,
        items,
    })
}

#[cfg(test)]
mod tests;
