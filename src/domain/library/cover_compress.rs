//! 曲库封面元数据统计、存量回填与内嵌封面批量无损音频流压缩引擎。
//!
//! 设计约束：
//! - 严格遵守音频文件真源与只读保护：仅在显式关闭 `dry_run` 时经 `replace_primary_embedded_cover_atomic`
//!   原子替换内嵌封面，绝不重编码音频流，也不触碰外置 Sidecar 文件；
//! - 写回成功后同步更新 `songs`、`artwork_refs` 以及 `song_landmarks` / `song_fingerprints` 的
//!   `file_mtime` / `file_size`，避免因仅压缩封面触发无谓的声学指纹与识曲索引重建。

use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use image::codecs::gif::GifDecoder;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{AnimationDecoder, DynamicImage, ImageEncoder, Rgb, RgbImage};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use utoipa::ToSchema;

use crate::core::db::connection::connect;
use crate::core::error::{MeloError, MeloResult};
use crate::domain::library::assets::read_asset;
use crate::domain::library::cover_cache::{CoverCache, probe_image_dimensions};
use crate::domain::library::lofty_reader::LoftyMetadataReader;
use crate::domain::library::metadata::MetadataReader;
use crate::domain::library::repository::LibraryRepository;
use crate::domain::library::service::LibraryService;
use crate::domain::library::tag_writer::replace_primary_embedded_cover_atomic;

#[cfg(test)]
mod tests;

/// 默认超大封面筛选阈值（1 MiB）。
pub const DEFAULT_COMPRESS_MIN_BYTES: u64 = 1024 * 1024;

/// 默认压缩最大边长（像素，长宽等比缩放且绝不放大）。
pub const DEFAULT_COMPRESS_MAX_DIM: u32 = 1200;

/// 默认 JPEG 压缩质量（1..=100，88 兼顾肉眼无损画质与高压缩率）。
pub const DEFAULT_COMPRESS_QUALITY: u8 = 88;

/// 单张封面允许读取的最大字节数（与封面缓存一致：16 MiB）。
const MAX_READ_COVER_BYTES: u64 = 16 * 1024 * 1024;

/// 封面压缩目标图片格式策略。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum CoverCompressFormat {
    /// 自动选择（默认）：存在真实透明像素（`alpha < 255`）保留 PNG，否则转为高画质 JPEG。
    #[default]
    Auto,
    /// 统一转为 JPEG（若原图存在透明像素则铺白底合成）。
    Jpeg,
    /// 保持 PNG 无损编码（仅通过缩尺寸与最佳压缩级别减小体积）。
    Png,
}

/// 封面统计查询参数。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct CoverLibraryStatsOptions {
    /// 判定为「超大封面」的最低字节门槛（默认 `1_048_576` 即 1 MiB）。
    #[serde(default = "default_min_bytes")]
    pub min_bytes: u64,
    /// 可选曲库根目录 ID 过滤。
    #[serde(default)]
    pub root_id: Option<i64>,
    /// 是否自动为存量缺失 `byte_size / width / height` 的 `artwork_refs` 回填元数据（默认 `true`）。
    #[serde(default = "crate::core::util::default_true")]
    pub backfill_metadata: bool,
    /// 返回 Top 超大封面的最大条数（默认 20，最大 200）。
    #[serde(default = "default_top_limit")]
    pub top_limit: usize,
}

impl Default for CoverLibraryStatsOptions {
    fn default() -> Self {
        Self {
            min_bytes: DEFAULT_COMPRESS_MIN_BYTES,
            root_id: None,
            backfill_metadata: true,
            top_limit: 20,
        }
    }
}

/// 按来源与图片格式分组的封面统计桶。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct CoverFormatBucket {
    /// 封面来源类型（`embedded` / `sidecar` / `overlay`）。
    pub source_kind: String,
    /// 图片 MIME（如 `image/jpeg`、`image/png`）。
    pub mime: String,
    /// 曲目数量。
    pub count: u64,
    /// 累计封面字节数。
    pub total_bytes: u64,
    /// 单曲平均封面字节数。
    pub avg_bytes: u64,
}

/// 封面体积分档统计。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct CoverSizeBuckets {
    /// `< 200 KB`
    pub under_200kb: u64,
    /// `200 KB .. 500 KB`
    pub kb_200_to_500: u64,
    /// `500 KB .. 1 MB`
    pub kb_500_to_1mb: u64,
    /// `1 MB .. 2 MB`
    pub mb_1_to_2: u64,
    /// `>= 2 MB`
    pub over_2mb: u64,
}

/// 单条超大封面摘要条目。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct OversizedCoverItem {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 歌曲标题。
    pub title: String,
    /// 音频格式（如 `flac` / `mp3` / `m4a`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_format: Option<String>,
    /// 封面来源类型。
    pub source_kind: String,
    /// 图片 MIME。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    /// 封面字节大小。
    pub byte_size: u64,
    /// 封面宽度（像素）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    /// 封面高度（像素）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// 音频文件路径。
    pub path: String,
}

/// 曲库封面元数据统计响应。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct CoverLibraryStatsResponse {
    /// 曲库（或指定根目录）总曲目数。
    pub total_songs: u64,
    /// 已关联封面的曲目数。
    pub songs_with_artwork: u64,
    /// 尚无单曲封面的曲目数。
    pub songs_without_artwork: u64,
    /// 本次查询顺带回填了体积/分辨率元数据的 `artwork_refs` 条数。
    pub backfilled_count: u64,
    /// 超大封面统计门槛（字节）。
    pub min_bytes: u64,
    /// 超过阈值的封面曲目数。
    pub oversized_count: u64,
    /// 超过阈值的封面总字节数。
    pub oversized_total_bytes: u64,
    /// 按 `(source_kind, mime)` 分组的汇总统计。
    pub by_format: Vec<CoverFormatBucket>,
    /// 按体积分档的封面分布。
    pub size_buckets: CoverSizeBuckets,
    /// 体积最大的前 N 张超大封面列表。
    pub top_oversized: Vec<OversizedCoverItem>,
}

/// 内嵌封面批量压缩请求参数。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct CompressCoversInput {
    /// 仅压缩内嵌封面字节数 `>= min_bytes` 的曲目（默认 1 MiB）。
    #[serde(default = "default_min_bytes")]
    pub min_bytes: u64,
    /// 最大边长像素上限（默认 1200，合法范围 `256..=4096`，绝不放大原图）。
    #[serde(default = "default_max_dim")]
    pub max_dim: u32,
    /// JPEG 压缩质量（默认 88，合法范围 `50..=98`）。
    #[serde(default = "default_quality")]
    pub quality: u8,
    /// 目标图片格式策略：`auto`（默认，无真透明转 JPEG）/ `jpeg` / `png`。
    #[serde(default)]
    pub format: CoverCompressFormat,
    /// 可选曲库根目录 ID 过滤。
    #[serde(default)]
    pub root_id: Option<i64>,
    /// 可选指定歌曲 ID 列表；留空扫描全部符合阈值的曲目。
    #[serde(default)]
    pub song_ids: Option<Vec<i64>>,
    /// 最多处理的候选曲目数量（可选）。
    #[serde(default)]
    pub limit: Option<usize>,
    /// 是否仅预览不写盘（默认 `true`，确保未经显式确认绝不修改原音频）。
    #[serde(default = "crate::core::util::default_true")]
    pub dry_run: bool,
}

impl Default for CompressCoversInput {
    fn default() -> Self {
        Self {
            min_bytes: DEFAULT_COMPRESS_MIN_BYTES,
            max_dim: DEFAULT_COMPRESS_MAX_DIM,
            quality: DEFAULT_COMPRESS_QUALITY,
            format: CoverCompressFormat::Auto,
            root_id: None,
            song_ids: None,
            limit: None,
            dry_run: true,
        }
    }
}

/// 单首歌曲的封面压缩执行结果明细。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct CompressCoverItemResult {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 歌曲标题。
    pub title: String,
    /// 音频格式（如 `mp3` / `flac` / `m4a`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_format: Option<String>,
    /// 执行状态：`compressed` / `would_compress` / `skipped_read_only` /
    /// `skipped_not_smaller` / `skipped_unsupported` / `skipped_animated_gif` / `error`。
    pub status: String,
    /// 原始图片 MIME。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_mime: Option<String>,
    /// 压缩后图片 MIME。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_mime: Option<String>,
    /// 原始封面字节数。
    pub original_bytes: u64,
    /// 压缩后封面字节数（跳过或失败时等于原始字节数）。
    pub new_bytes: u64,
    /// 原始宽度。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_width: Option<u32>,
    /// 原始高度。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_height: Option<u32>,
    /// 压缩后宽度。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_width: Option<u32>,
    /// 压缩后高度。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_height: Option<u32>,
    /// 附加说明或错误信息。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// 批量压缩内嵌封面的汇总响应。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct CompressCoversResult {
    /// 本次是否为只读预览模式。
    pub dry_run: bool,
    /// 实际检查的内嵌封面曲目总数。
    pub scanned_songs: usize,
    /// 达到 `min_bytes` 阈值的候选曲目数。
    pub candidate_songs: usize,
    /// 成功压缩（或预览计划压缩）的曲目数。
    pub compressed_songs: usize,
    /// 因只读保护跳过的曲目数。
    pub skipped_read_only: usize,
    /// 因压缩后未变小而跳过的曲目数。
    pub skipped_not_smaller: usize,
    /// 因音频容器或图片格式不受支持（含动图 GIF）而跳过的曲目数。
    pub skipped_unsupported: usize,
    /// 执行出错的曲目数。
    pub error_count: usize,
    /// 命中压缩曲目的原始封面总字节数。
    pub original_total_bytes: u64,
    /// 命中压缩曲目的压缩后封面总字节数。
    pub compressed_total_bytes: u64,
    /// 预计或实际节省的总字节数。
    pub saved_bytes: u64,
    /// 逐曲目执行明细。
    pub items: Vec<CompressCoverItemResult>,
}

/// 纯函数图片压缩的结果枚举。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompressedCoverOutcome {
    /// 压缩成功且体积严格小于原图。
    Compressed {
        bytes: Vec<u8>,
        mime: &'static str,
        original_width: u32,
        original_height: u32,
        new_width: u32,
        new_height: u32,
    },
    /// 压缩后体积未缩小，自动跳过以免越压越大。
    SkippedNotSmaller {
        original_width: u32,
        original_height: u32,
        encoded_bytes: usize,
    },
    /// 检测到多帧动态 GIF，默认跳过以免丢失动画。
    SkippedAnimatedGif,
}

fn default_min_bytes() -> u64 {
    DEFAULT_COMPRESS_MIN_BYTES
}

fn default_max_dim() -> u32 {
    DEFAULT_COMPRESS_MAX_DIM
}

fn default_quality() -> u8 {
    DEFAULT_COMPRESS_QUALITY
}

fn default_top_limit() -> usize {
    20
}

/// 解析人类可读字节大小字符串（支持 `1M`、`1.5MB`、`500K`、`1048576` 等）。
///
/// # 参数
/// - `raw`：原始大小文本
///
/// # 返回值
/// - `Result<u64, String>`：解析出的字节数或错误说明
pub fn parse_byte_size_spec(raw: &str) -> Result<u64, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("字节大小不能为空".to_string());
    }
    let lower = trimmed.to_ascii_lowercase();
    let (num_str, multiplier): (&str, f64) = if let Some(v) = lower
        .strip_suffix("gib")
        .or_else(|| lower.strip_suffix("gb"))
        .or_else(|| lower.strip_suffix('g'))
    {
        (v, 1024.0 * 1024.0 * 1024.0)
    } else if let Some(v) = lower
        .strip_suffix("mib")
        .or_else(|| lower.strip_suffix("mb"))
        .or_else(|| lower.strip_suffix('m'))
    {
        (v, 1024.0 * 1024.0)
    } else if let Some(v) = lower
        .strip_suffix("kib")
        .or_else(|| lower.strip_suffix("kb"))
        .or_else(|| lower.strip_suffix('k'))
    {
        (v, 1024.0)
    } else if let Some(v) = lower.strip_suffix('b') {
        (v, 1.0)
    } else {
        (lower.as_str(), 1.0)
    };
    let value: f64 = num_str
        .trim()
        .parse()
        .map_err(|_| format!("无效的字节大小表达：{raw}"))?;
    if !value.is_finite() || value < 0.0 {
        return Err(format!("字节大小必须为非负有限数：{raw}"));
    }
    Ok((value * multiplier).round() as u64)
}

/// 检查图片是否为多帧动态 GIF。
fn is_animated_gif(bytes: &[u8]) -> bool {
    if bytes.len() < 6 || (&bytes[..6] != b"GIF87a" && &bytes[..6] != b"GIF89a") {
        return false;
    }
    let Ok(decoder) = GifDecoder::new(Cursor::new(bytes)) else {
        return false;
    };
    decoder.into_frames().take(2).count() > 1
}

/// 检查已解码图片是否包含真实的半透明/透明像素（`alpha < 255`）。
fn has_non_opaque_alpha(img: &DynamicImage) -> bool {
    if !img.color().has_alpha() {
        return false;
    }
    img.to_rgba8().pixels().any(|px| px.0[3] < 255)
}

/// 将带透明通道的图片以白底合成转换为不透明 `RgbImage`（供强制转 JPEG 时使用）。
fn flatten_to_rgb8_on_white(img: &DynamicImage) -> RgbImage {
    if !img.color().has_alpha() {
        return img.to_rgb8();
    }
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut out = RgbImage::new(w, h);
    for (x, y, px) in rgba.enumerate_pixels() {
        let a = u16::from(px.0[3]);
        let inv = 255u16.saturating_sub(a);
        let r = ((u16::from(px.0[0]) * a + 255 * inv + 127) / 255) as u8;
        let g = ((u16::from(px.0[1]) * a + 255 * inv + 127) / 255) as u8;
        let b = ((u16::from(px.0[2]) * a + 255 * inv + 127) / 255) as u8;
        out.put_pixel(x, y, Rgb([r, g, b]));
    }
    out
}

/// 对单张封面图片字节执行缩放与重编码压缩（纯函数，不触碰任何文件）。
///
/// 规则：
/// - 检测动态 GIF 并自动跳过以免丢失动画；
/// - 仅在宽或高大于 `max_dim` 时使用 `Lanczos3` 等比缩小，绝不放大原图；
/// - `Auto` 策略仅当存在真实透明像素时保留 PNG，否则转为指定质量 JPEG；
/// - 若编码后体积未严格小于原图，返回 `SkippedNotSmaller` 避免越压越大。
///
/// # 参数
/// - `bytes`：原始封面图片字节
/// - `max_dim`：允许的最大边长（像素）
/// - `quality`：JPEG 编码质量（50..=98）
/// - `format`：目标格式策略（`Auto` / `Jpeg` / `Png`）
///
/// # 返回值
/// - `MeloResult<CompressedCoverOutcome>`：压缩结果或跳过原因
pub fn compress_cover_image(
    bytes: &[u8],
    max_dim: u32,
    quality: u8,
    format: CoverCompressFormat,
) -> MeloResult<CompressedCoverOutcome> {
    if bytes.is_empty() {
        return Err(MeloError::Message("empty_cover_bytes".to_string()));
    }
    if is_animated_gif(bytes) {
        return Ok(CompressedCoverOutcome::SkippedAnimatedGif);
    }

    let img = image::load_from_memory(bytes)
        .map_err(|err| MeloError::Message(format!("decode_cover_failed: {err}")))?;
    let original_width = img.width();
    let original_height = img.height();

    let clamped_dim = max_dim.clamp(256, 4096);
    let clamped_quality = quality.clamp(50, 98);
    let resized = if original_width > clamped_dim || original_height > clamped_dim {
        img.resize(
            clamped_dim,
            clamped_dim,
            image::imageops::FilterType::Lanczos3,
        )
    } else {
        img
    };
    let new_width = resized.width();
    let new_height = resized.height();

    let target_png = match format {
        CoverCompressFormat::Png => true,
        CoverCompressFormat::Jpeg => false,
        CoverCompressFormat::Auto => has_non_opaque_alpha(&resized),
    };

    let mut out = Vec::new();
    let target_mime = if target_png {
        let rgba = resized.to_rgba8();
        let encoder =
            PngEncoder::new_with_quality(&mut out, CompressionType::Best, FilterType::Adaptive);
        encoder
            .write_image(
                &rgba,
                new_width,
                new_height,
                image::ExtendedColorType::Rgba8,
            )
            .map_err(|err| MeloError::Message(format!("encode_png_failed: {err}")))?;
        "image/png"
    } else {
        let rgb = flatten_to_rgb8_on_white(&resized);
        let mut cursor = Cursor::new(&mut out);
        let mut encoder = JpegEncoder::new_with_quality(&mut cursor, clamped_quality);
        encoder
            .encode_image(&rgb)
            .map_err(|err| MeloError::Message(format!("encode_jpeg_failed: {err}")))?;
        "image/jpeg"
    };

    if out.len() >= bytes.len() {
        return Ok(CompressedCoverOutcome::SkippedNotSmaller {
            original_width,
            original_height,
            encoded_bytes: out.len(),
        });
    }

    Ok(CompressedCoverOutcome::Compressed {
        bytes: out,
        mime: target_mime,
        original_width,
        original_height,
        new_width,
        new_height,
    })
}

/// 判断歌曲的格式字符串是否属于支持安全原子替换内嵌封面的主力音频格式。
fn is_supported_audio_format_hint(format: Option<&str>, path: &Path) -> bool {
    let ext = format
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            path.extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
        });
    matches!(
        ext.as_deref(),
        Some("mp3" | "flac" | "m4a" | "mp4" | "ogg" | "opus")
    )
}

struct ArtworkRowForBackfill {
    ref_id: i64,
    source_kind: String,
    source_path: Option<String>,
    cache_path: Option<String>,
    song_path: String,
}

/// 为存量缺失 `byte_size / width / height` 的 `artwork_refs` 回填元数据（只读原文件或本地缓存）。
async fn backfill_missing_artwork_metadata(
    library: &LibraryService,
    root_id: Option<i64>,
) -> MeloResult<u64> {
    let pool = connect(library.settings()).await?;
    let mut sql = String::from(
        "SELECT ar.id AS ref_id, ar.source_kind, ar.source_path, ar.cache_path, s.path AS song_path
         FROM artwork_refs ar
         INNER JOIN songs s ON s.id = ar.owner_id
         WHERE ar.owner_kind = 'song'
           AND (ar.byte_size IS NULL OR ar.width IS NULL OR ar.height IS NULL)",
    );
    if root_id.is_some() {
        sql.push_str(" AND s.root_id = ?");
    }
    let mut q = sqlx::query(sqlx::AssertSqlSafe(sql));
    if let Some(rid) = root_id {
        q = q.bind(rid);
    }
    let rows = q
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    if rows.is_empty() {
        return Ok(0);
    }

    let items: Vec<ArtworkRowForBackfill> = rows
        .into_iter()
        .map(|row| ArtworkRowForBackfill {
            ref_id: row.try_get("ref_id").unwrap_or_default(),
            source_kind: row.try_get("source_kind").unwrap_or_default(),
            source_path: row.try_get("source_path").ok(),
            cache_path: row.try_get("cache_path").ok(),
            song_path: row.try_get("song_path").unwrap_or_default(),
        })
        .collect();

    let cache = CoverCache::from_settings(library.settings());
    let computed: Vec<(i64, i64, Option<i64>, Option<i64>)> =
        tokio::task::spawn_blocking(move || {
            let mut updates = Vec::new();
            for item in items {
                let bytes = resolve_artwork_bytes_readonly(&cache, &item);
                if let Some(bytes) = bytes {
                    let (w, h) = probe_image_dimensions(&bytes);
                    updates.push((
                        item.ref_id,
                        bytes.len() as i64,
                        w.map(i64::from),
                        h.map(i64::from),
                    ));
                }
            }
            updates
        })
        .await
        .map_err(|err| MeloError::Message(format!("artwork_backfill_join_failed: {err}")))?;

    if computed.is_empty() {
        return Ok(0);
    }

    let mut tx = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    let mut updated_count = 0u64;
    for (ref_id, byte_size, width, height) in computed {
        sqlx::query(
            "UPDATE artwork_refs
             SET byte_size = ?, width = ?, height = ?
             WHERE id = ?",
        )
        .bind(byte_size)
        .bind(width)
        .bind(height)
        .bind(ref_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
        updated_count += 1;
    }
    tx.commit()
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    Ok(updated_count)
}

/// 优先从本地封面缓存读取原图字节，缺失时回退到外置文件或内嵌音频只读提取。
fn resolve_artwork_bytes_readonly(
    cache: &CoverCache,
    item: &ArtworkRowForBackfill,
) -> Option<Vec<u8>> {
    if let Some(rel) = item.cache_path.as_deref() {
        let full_path = cache.absolute_path(rel);
        if full_path.is_file()
            && let Ok(bytes) = read_asset(&full_path, MAX_READ_COVER_BYTES)
        {
            return Some(bytes);
        }
    }
    if item.source_kind == "sidecar"
        && let Some(src) = item.source_path.as_deref()
        && let Ok(bytes) = read_asset(Path::new(src), MAX_READ_COVER_BYTES)
    {
        return Some(bytes);
    }
    if item.source_kind == "embedded" {
        let path = Path::new(&item.song_path);
        if path.is_file()
            && let Ok(meta) = LoftyMetadataReader.read(path)
            && let Some(art) = meta.embedded_artwork
        {
            return Some(art.bytes);
        }
    }
    None
}

/// 查询曲库封面格式分布、体积分档与 Top 超大封面列表（可选自动回填存量 `artwork_refs` 元数据）。
///
/// # 参数
/// - `library`：曲库服务
/// - `options`：统计筛选与回填选项
///
/// # 返回值
/// - `MeloResult<CoverLibraryStatsResponse>`：完整封面统计报告
pub async fn get_cover_library_stats(
    library: &LibraryService,
    options: &CoverLibraryStatsOptions,
) -> MeloResult<CoverLibraryStatsResponse> {
    let backfilled_count = if options.backfill_metadata {
        backfill_missing_artwork_metadata(library, options.root_id).await?
    } else {
        0
    };

    let pool = connect(library.settings()).await?;
    let mut sql = String::from(
        "SELECT s.id AS song_id, s.title, s.format AS audio_format, s.path,
                ar.source_kind, ar.mime, ar.byte_size, ar.width, ar.height
         FROM songs s
         LEFT JOIN artwork_refs ar ON ar.owner_kind = 'song' AND ar.owner_id = s.id
         WHERE 1 = 1",
    );
    if options.root_id.is_some() {
        sql.push_str(" AND s.root_id = ?");
    }
    let mut q = sqlx::query(sqlx::AssertSqlSafe(sql));
    if let Some(rid) = options.root_id {
        q = q.bind(rid);
    }
    let rows = q
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

    let total_songs = rows.len() as u64;
    let mut songs_with_artwork = 0u64;
    let mut songs_without_artwork = 0u64;
    let mut oversized_count = 0u64;
    let mut oversized_total_bytes = 0u64;
    let mut size_buckets = CoverSizeBuckets::default();
    let mut format_map: BTreeMap<(String, String), (u64, u64)> = BTreeMap::new();
    let mut oversized_items: Vec<OversizedCoverItem> = Vec::new();

    for row in rows {
        let source_kind: Option<String> = row.try_get("source_kind").ok();
        let Some(source_kind) = source_kind else {
            songs_without_artwork += 1;
            continue;
        };
        songs_with_artwork += 1;
        let mime: Option<String> = row.try_get("mime").ok();
        let mime_key = mime.clone().unwrap_or_else(|| "unknown".to_string());
        let byte_size = row
            .try_get::<Option<i64>, _>("byte_size")
            .ok()
            .flatten()
            .unwrap_or(0)
            .max(0) as u64;
        let width = row
            .try_get::<Option<i64>, _>("width")
            .ok()
            .flatten()
            .and_then(|v| u32::try_from(v).ok());
        let height = row
            .try_get::<Option<i64>, _>("height")
            .ok()
            .flatten()
            .and_then(|v| u32::try_from(v).ok());

        let entry = format_map
            .entry((source_kind.clone(), mime_key))
            .or_insert((0, 0));
        entry.0 += 1;
        entry.1 += byte_size;

        if byte_size > 0 {
            if byte_size < 200 * 1024 {
                size_buckets.under_200kb += 1;
            } else if byte_size < 500 * 1024 {
                size_buckets.kb_200_to_500 += 1;
            } else if byte_size < 1024 * 1024 {
                size_buckets.kb_500_to_1mb += 1;
            } else if byte_size < 2 * 1024 * 1024 {
                size_buckets.mb_1_to_2 += 1;
            } else {
                size_buckets.over_2mb += 1;
            }
        }

        if byte_size >= options.min_bytes {
            oversized_count += 1;
            oversized_total_bytes += byte_size;
            oversized_items.push(OversizedCoverItem {
                song_id: row.try_get("song_id").unwrap_or_default(),
                title: row.try_get("title").unwrap_or_default(),
                audio_format: row.try_get("audio_format").ok(),
                source_kind,
                mime,
                byte_size,
                width,
                height,
                path: row.try_get("path").unwrap_or_default(),
            });
        }
    }

    let mut by_format: Vec<CoverFormatBucket> = format_map
        .into_iter()
        .map(
            |((source_kind, mime), (count, total_bytes))| CoverFormatBucket {
                source_kind,
                mime,
                count,
                total_bytes,
                avg_bytes: total_bytes.checked_div(count).unwrap_or(0),
            },
        )
        .collect();
    by_format.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| b.total_bytes.cmp(&a.total_bytes))
    });

    oversized_items.sort_by(|a, b| {
        b.byte_size
            .cmp(&a.byte_size)
            .then_with(|| a.song_id.cmp(&b.song_id))
    });
    let top_limit = options.top_limit.clamp(1, 200);
    oversized_items.truncate(top_limit);

    Ok(CoverLibraryStatsResponse {
        total_songs,
        songs_with_artwork,
        songs_without_artwork,
        backfilled_count,
        min_bytes: options.min_bytes,
        oversized_count,
        oversized_total_bytes,
        by_format,
        size_buckets,
        top_oversized: oversized_items,
    })
}

struct CandidateEmbeddedCoverSong {
    song_id: i64,
    title: String,
    path: PathBuf,
    audio_format: Option<String>,
    old_file_mtime: i64,
    known_mime: Option<String>,
    known_byte_size: Option<u64>,
}

/// 批量预览或原子压缩曲库中的超大内嵌封面（默认 `dry_run = true`）。
///
/// 安全流程：
/// 1. 先自动补齐缺失的 `artwork_refs` 体积元数据，精准筛选 `>= min_bytes` 的内嵌封面候选；
/// 2. 逐曲检查只读保护与音频容器支持（MP3 / FLAC / M4A / OGG / Opus）；
/// 3. 在阻塞线程池只读提取内嵌封面并试压，仅在体积严格变小时计为可压缩；
/// 4. 非 `dry_run` 时调用 `replace_primary_embedded_cover_atomic` 原子写回，随后同步更新
///    `songs`、`artwork_refs`、`song_landmarks` 与 `song_fingerprints` 的文件元信息。
///
/// # 参数
/// - `library`：曲库服务
/// - `input`：压缩阈值、最大边长、质量、目标格式与演练开关
///
/// # 返回值
/// - `MeloResult<CompressCoversResult>`：汇总统计与逐曲目执行明细
pub async fn compress_library_covers(
    library: &LibraryService,
    input: &CompressCoversInput,
) -> MeloResult<CompressCoversResult> {
    // 筛选前先回填存量缺失的封面大小元数据，避免漏扫从未统计过的老曲库
    let _ = backfill_missing_artwork_metadata(library, input.root_id).await?;

    let pool = connect(library.settings()).await?;
    let mut sql = String::from(
        "SELECT s.id AS song_id, s.title, s.path, s.format AS audio_format, s.file_mtime,
                ar.mime, ar.byte_size
         FROM songs s
         INNER JOIN artwork_refs ar ON ar.owner_kind = 'song' AND ar.owner_id = s.id
         WHERE ar.source_kind = 'embedded'",
    );
    if input.root_id.is_some() {
        sql.push_str(" AND s.root_id = ?");
    }
    if let Some(ids) = input.song_ids.as_ref().filter(|v| !v.is_empty()) {
        let placeholders = vec!["?"; ids.len()].join(", ");
        sql.push_str(&format!(" AND s.id IN ({placeholders})"));
    }
    sql.push_str(" ORDER BY COALESCE(ar.byte_size, 0) DESC, s.id ASC");

    let mut q = sqlx::query(sqlx::AssertSqlSafe(sql));
    if let Some(rid) = input.root_id {
        q = q.bind(rid);
    }
    if let Some(ids) = input.song_ids.as_ref().filter(|v| !v.is_empty()) {
        for &id in ids {
            q = q.bind(id);
        }
    }

    let rows = q
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

    let scanned_songs = rows.len();
    let mut candidates = Vec::new();
    for row in rows {
        let known_byte_size = row
            .try_get::<Option<i64>, _>("byte_size")
            .ok()
            .flatten()
            .and_then(|v| u64::try_from(v).ok());
        // 若已知体积明确小于阈值则直接跳过，免去无谓读盘
        if let Some(sz) = known_byte_size
            && sz < input.min_bytes
        {
            continue;
        }
        candidates.push(CandidateEmbeddedCoverSong {
            song_id: row.try_get("song_id").unwrap_or_default(),
            title: row.try_get("title").unwrap_or_default(),
            path: PathBuf::from(row.try_get::<String, _>("path").unwrap_or_default()),
            audio_format: row.try_get("audio_format").ok(),
            old_file_mtime: row.try_get("file_mtime").unwrap_or(0),
            known_mime: row.try_get("mime").ok(),
            known_byte_size,
        });
    }
    if let Some(limit) = input.limit {
        candidates.truncate(limit);
    }

    let mut result = CompressCoversResult {
        dry_run: input.dry_run,
        scanned_songs,
        candidate_songs: 0,
        compressed_songs: 0,
        skipped_read_only: 0,
        skipped_not_smaller: 0,
        skipped_unsupported: 0,
        error_count: 0,
        original_total_bytes: 0,
        compressed_total_bytes: 0,
        saved_bytes: 0,
        items: Vec::with_capacity(candidates.len()),
    };

    let cache = CoverCache::from_settings(library.settings());

    for song in candidates {
        if !song.path.is_file() {
            result.candidate_songs += 1;
            result.error_count += 1;
            result.items.push(CompressCoverItemResult {
                song_id: song.song_id,
                title: song.title,
                audio_format: song.audio_format,
                status: "error".to_string(),
                original_mime: song.known_mime,
                new_mime: None,
                original_bytes: song.known_byte_size.unwrap_or(0),
                new_bytes: song.known_byte_size.unwrap_or(0),
                original_width: None,
                original_height: None,
                new_width: None,
                new_height: None,
                message: Some("audio_file_not_found".to_string()),
            });
            continue;
        }

        if !is_supported_audio_format_hint(song.audio_format.as_deref(), &song.path) {
            result.candidate_songs += 1;
            result.skipped_unsupported += 1;
            result.items.push(CompressCoverItemResult {
                song_id: song.song_id,
                title: song.title,
                audio_format: song.audio_format,
                status: "skipped_unsupported".to_string(),
                original_mime: song.known_mime,
                new_mime: None,
                original_bytes: song.known_byte_size.unwrap_or(0),
                new_bytes: song.known_byte_size.unwrap_or(0),
                original_width: None,
                original_height: None,
                new_width: None,
                new_height: None,
                message: Some("仅支持 MP3 / FLAC / M4A / OGG / Opus 内嵌封面原子压缩".to_string()),
            });
            continue;
        }

        let is_read_only = library.check_writable(&song.path).await.is_err();
        if is_read_only && !input.dry_run {
            result.candidate_songs += 1;
            result.skipped_read_only += 1;
            result.items.push(CompressCoverItemResult {
                song_id: song.song_id,
                title: song.title,
                audio_format: song.audio_format,
                status: "skipped_read_only".to_string(),
                original_mime: song.known_mime,
                new_mime: None,
                original_bytes: song.known_byte_size.unwrap_or(0),
                new_bytes: song.known_byte_size.unwrap_or(0),
                original_width: None,
                original_height: None,
                new_width: None,
                new_height: None,
                message: Some("曲库或该根目录处于只读保护状态".to_string()),
            });
            continue;
        }

        let path_clone = song.path.clone();
        let max_dim = input.max_dim;
        let quality = input.quality;
        let format = input.format;
        let min_bytes = input.min_bytes;
        let dry_run = input.dry_run;
        let cache_clone = cache.clone();

        let worker_res = tokio::task::spawn_blocking(move || {
            let meta = LoftyMetadataReader.read(&path_clone)?;
            let Some(artwork) = meta.embedded_artwork else {
                return Ok::<_, MeloError>(None);
            };
            let orig_bytes = artwork.bytes.len() as u64;
            if orig_bytes < min_bytes {
                return Ok(None);
            }
            let orig_mime = crate::core::util::sniff_image_mime_and_ext(
                &artwork.bytes,
                artwork.mime.as_deref(),
            )
            .map(|(m, _)| m.to_string())
            .or(artwork.mime.clone());

            let outcome = compress_cover_image(&artwork.bytes, max_dim, quality, format)?;
            if dry_run {
                return Ok(Some((orig_bytes, orig_mime, outcome, None, None)));
            }

            match outcome {
                CompressedCoverOutcome::Compressed {
                    bytes,
                    mime,
                    original_width,
                    original_height,
                    new_width,
                    new_height,
                } => {
                    replace_primary_embedded_cover_atomic(&path_clone, bytes.clone(), mime, false)?;
                    let stats = LibraryRepository::file_stats(&path_clone)?;
                    let stored = cache_clone.store_bytes(&bytes, Some(mime))?;
                    Ok(Some((
                        orig_bytes,
                        orig_mime,
                        CompressedCoverOutcome::Compressed {
                            bytes,
                            mime,
                            original_width,
                            original_height,
                            new_width,
                            new_height,
                        },
                        Some(stats),
                        Some(stored),
                    )))
                }
                other => Ok(Some((orig_bytes, orig_mime, other, None, None))),
            }
        })
        .await
        .map_err(|err| MeloError::Message(format!("cover_compress_worker_failed: {err}")))?;

        match worker_res {
            Ok(None) => {
                // 实际内嵌封面缺失或小于阈值，不计入候选
            }
            Ok(Some((orig_bytes, orig_mime, outcome, new_stats, stored_cover))) => {
                result.candidate_songs += 1;
                match outcome {
                    CompressedCoverOutcome::Compressed {
                        bytes,
                        mime,
                        original_width,
                        original_height,
                        new_width,
                        new_height,
                    } => {
                        let new_bytes = bytes.len() as u64;
                        if !dry_run && let (Some(stats), Some(stored)) = (new_stats, stored_cover) {
                            sync_db_after_cover_compress(
                                &pool,
                                song.song_id,
                                song.old_file_mtime,
                                &stats,
                                &stored,
                            )
                            .await?;
                        }

                        result.compressed_songs += 1;
                        result.original_total_bytes += orig_bytes;
                        result.compressed_total_bytes += new_bytes;
                        result.saved_bytes += orig_bytes.saturating_sub(new_bytes);
                        result.items.push(CompressCoverItemResult {
                            song_id: song.song_id,
                            title: song.title,
                            audio_format: song.audio_format,
                            status: if dry_run {
                                if is_read_only {
                                    "skipped_read_only".to_string()
                                } else {
                                    "would_compress".to_string()
                                }
                            } else {
                                "compressed".to_string()
                            },
                            original_mime: orig_mime,
                            new_mime: Some(mime.to_string()),
                            original_bytes: orig_bytes,
                            new_bytes,
                            original_width: Some(original_width),
                            original_height: Some(original_height),
                            new_width: Some(new_width),
                            new_height: Some(new_height),
                            message: if dry_run && is_read_only {
                                Some("预览命中，但曲库只读：正式执行时将被跳过".to_string())
                            } else {
                                None
                            },
                        });
                    }
                    CompressedCoverOutcome::SkippedNotSmaller {
                        original_width,
                        original_height,
                        encoded_bytes,
                    } => {
                        result.skipped_not_smaller += 1;
                        result.items.push(CompressCoverItemResult {
                            song_id: song.song_id,
                            title: song.title,
                            audio_format: song.audio_format,
                            status: "skipped_not_smaller".to_string(),
                            original_mime: orig_mime,
                            new_mime: None,
                            original_bytes: orig_bytes,
                            new_bytes: orig_bytes,
                            original_width: Some(original_width),
                            original_height: Some(original_height),
                            new_width: Some(original_width),
                            new_height: Some(original_height),
                            message: Some(format!(
                                "重编码后体积 {encoded_bytes} B 未小于原图 {orig_bytes} B，已跳过"
                            )),
                        });
                    }
                    CompressedCoverOutcome::SkippedAnimatedGif => {
                        result.skipped_unsupported += 1;
                        result.items.push(CompressCoverItemResult {
                            song_id: song.song_id,
                            title: song.title,
                            audio_format: song.audio_format,
                            status: "skipped_animated_gif".to_string(),
                            original_mime: orig_mime,
                            new_mime: None,
                            original_bytes: orig_bytes,
                            new_bytes: orig_bytes,
                            original_width: None,
                            original_height: None,
                            new_width: None,
                            new_height: None,
                            message: Some("检测到多帧动图 GIF，已跳过以避免丢失动画".to_string()),
                        });
                    }
                }
            }
            Err(err) => {
                result.candidate_songs += 1;
                result.error_count += 1;
                result.items.push(CompressCoverItemResult {
                    song_id: song.song_id,
                    title: song.title,
                    audio_format: song.audio_format,
                    status: "error".to_string(),
                    original_mime: song.known_mime,
                    new_mime: None,
                    original_bytes: song.known_byte_size.unwrap_or(0),
                    new_bytes: song.known_byte_size.unwrap_or(0),
                    original_width: None,
                    original_height: None,
                    new_width: None,
                    new_height: None,
                    message: Some(err.to_string()),
                });
            }
        }
    }

    Ok(result)
}

/// 原子写回压缩封面后，在单个 SQLite 事务中同步歌曲文件元信息、封面缓存引用与声学索引时间戳。
async fn sync_db_after_cover_compress(
    pool: &sqlx::SqlitePool,
    song_id: i64,
    old_file_mtime: i64,
    stats: &crate::domain::library::repository::FileStats,
    stored: &crate::domain::library::cover_cache::StoredCover,
) -> MeloResult<()> {
    let now = crate::core::db::now_text();
    let mut tx = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

    sqlx::query(
        "UPDATE songs
         SET file_size = ?, file_mtime = ?, scan_fingerprint = ?, updated_at = ?
         WHERE id = ?",
    )
    .bind(stats.size)
    .bind(stats.mtime)
    .bind(stats.fingerprint)
    .bind(&now)
    .bind(song_id)
    .execute(&mut *tx)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    sqlx::query(
        "UPDATE artwork_refs
         SET mime = ?, cache_path = ?, hash = ?, byte_size = ?, width = ?, height = ?, updated_at = ?
         WHERE owner_kind = 'song' AND owner_id = ? AND source_kind = 'embedded'",
    )
    .bind(&stored.mime)
    .bind(&stored.relative_path)
    .bind(&stored.hash)
    .bind(stored.byte_size as i64)
    .bind(stored.width.map(i64::from))
    .bind(stored.height.map(i64::from))
    .bind(&now)
    .bind(song_id)
    .execute(&mut *tx)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    // 音频 PCM 流完全未改动，仅同步已对齐旧 mtime 的声学索引时间戳，防止误判为过期重算
    sqlx::query(
        "UPDATE song_landmarks
         SET file_mtime = ?, file_size = ?
         WHERE song_id = ? AND file_mtime = ?",
    )
    .bind(stats.mtime)
    .bind(stats.size)
    .bind(song_id)
    .bind(old_file_mtime)
    .execute(&mut *tx)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    sqlx::query(
        "UPDATE song_fingerprints
         SET file_mtime = ?, file_size = ?
         WHERE song_id = ? AND file_mtime = ?",
    )
    .bind(stats.mtime)
    .bind(stats.size)
    .bind(song_id)
    .bind(old_file_mtime)
    .execute(&mut *tx)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    tx.commit()
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    Ok(())
}
