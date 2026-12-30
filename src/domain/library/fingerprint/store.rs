//! 声学指纹 SQLite 读写持久化、覆盖率统计与曲库查重查询入口。

use std::collections::{HashMap, HashSet};

use sqlx::{Row, SqlitePool};

use crate::core::config::settings::Settings;
use crate::core::db::connection::connect;
use crate::core::error::{MeloError, MeloResult};

use super::codec::{decode_raw_fingerprint, decompress_chromaprint_base64, encode_raw_fingerprint};
use super::manager::FingerprintManager;
use super::matcher::{
    assemble_duplicates_report_from_edges, canonical_pair, compute_acoustic_edges_fast,
};
use super::types::{
    AcousticCacheVersion, ComputedFingerprint, DuplicateCandidateRow, DuplicateMatchKind,
    DuplicatesReport, FingerprintCoverageSummary,
};

/// 进程内声学查重边缓存的最低相似度底线（与前端滑块 75%~95% 下限对齐）。
const ACOUSTIC_CACHE_FLOOR: f64 = 0.75;

/// 查询当前曲库声学指纹覆盖率统计摘要。
///
/// # 参数
/// - `settings`：全局配置
///
/// # 返回值
/// - `MeloResult<FingerprintCoverageSummary>`：声学指纹覆盖统计
pub async fn get_fingerprint_coverage(
    settings: &Settings,
) -> MeloResult<FingerprintCoverageSummary> {
    let pool = connect(settings).await?;
    get_fingerprint_coverage_with_pool(&pool).await
}

async fn get_fingerprint_coverage_with_pool(
    pool: &SqlitePool,
) -> MeloResult<FingerprintCoverageSummary> {
    let row = sqlx::query(
        "SELECT
            COUNT(s.id) AS total_songs,
            SUM(CASE WHEN sf.fingerprint_raw IS NOT NULL THEN 1 ELSE 0 END) AS fingerprinted_songs,
            SUM(CASE WHEN sf.fingerprint_raw IS NOT NULL AND sf.source = 'tag' THEN 1 ELSE 0 END) AS tag_source_songs,
            SUM(CASE WHEN sf.fingerprint_raw IS NOT NULL AND sf.source = 'computed' THEN 1 ELSE 0 END) AS computed_source_songs,
            SUM(CASE WHEN sf.fingerprint_raw IS NULL THEN 1 ELSE 0 END) AS missing_songs,
            SUM(CASE WHEN sf.fingerprint_raw IS NOT NULL AND sf.file_mtime != s.file_mtime THEN 1 ELSE 0 END) AS stale_songs,
            SUM(CASE WHEN sf.acoustid_id IS NOT NULL AND sf.acoustid_id != '' THEN 1 ELSE 0 END) AS acoustid_tagged_songs
         FROM songs s
         LEFT JOIN song_fingerprints sf ON sf.song_id = s.id",
    )
    .fetch_one(pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    let db_err = |err: sqlx::Error| MeloError::Message(err.to_string());
    Ok(FingerprintCoverageSummary {
        total_songs: row.try_get::<i64, _>("total_songs").map_err(db_err)?.max(0) as u64,
        fingerprinted_songs: row
            .try_get::<Option<i64>, _>("fingerprinted_songs")
            .map_err(db_err)?
            .unwrap_or(0)
            .max(0) as u64,
        tag_source_songs: row
            .try_get::<Option<i64>, _>("tag_source_songs")
            .map_err(db_err)?
            .unwrap_or(0)
            .max(0) as u64,
        computed_source_songs: row
            .try_get::<Option<i64>, _>("computed_source_songs")
            .map_err(db_err)?
            .unwrap_or(0)
            .max(0) as u64,
        missing_songs: row
            .try_get::<Option<i64>, _>("missing_songs")
            .map_err(db_err)?
            .unwrap_or(0)
            .max(0) as u64,
        stale_songs: row
            .try_get::<Option<i64>, _>("stale_songs")
            .map_err(db_err)?
            .unwrap_or(0)
            .max(0) as u64,
        acoustid_tagged_songs: row
            .try_get::<Option<i64>, _>("acoustid_tagged_songs")
            .map_err(db_err)?
            .unwrap_or(0)
            .max(0) as u64,
    })
}

/// 将从音频标签中免费提取的 `ACOUSTID_ID` / `ACOUSTID_FINGERPRINT` 写入 `song_fingerprints`。
///
/// 约束：不会覆盖已由本地精确计算且 `file_mtime` 匹配的 `computed` 原始指纹，仅补充缺失字段。
///
/// # 参数
/// - `tx`：正在进行的 SQLite 写入事务
/// - `song_id`：歌曲 ID
/// - `acoustid_id`：音频标签中的 `ACOUSTID_ID`
/// - `acoustid_fingerprint`：音频标签中的 `ACOUSTID_FINGERPRINT`
/// - `file_size`：文件大小
/// - `file_mtime`：文件修改时间戳
/// - `now`：当前 RFC3339 时间字符串
///
/// # 返回值
/// - `MeloResult<()>`：写入结果
pub(crate) async fn upsert_tag_fingerprint_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    song_id: i64,
    acoustid_id: Option<&str>,
    acoustid_fingerprint: Option<&str>,
    file_size: i64,
    file_mtime: i64,
    now: &str,
) -> MeloResult<()> {
    let clean_id = acoustid_id.map(str::trim).filter(|s| !s.is_empty());
    let clean_fp = acoustid_fingerprint
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if clean_id.is_none() && clean_fp.is_none() {
        return Ok(());
    }

    let (alg_ver, raw_blob) = match clean_fp.and_then(decompress_chromaprint_base64) {
        Some((ver, raw)) if !raw.is_empty() => (i64::from(ver), Some(encode_raw_fingerprint(&raw))),
        _ => (2i64, None),
    };

    sqlx::query(
        "INSERT INTO song_fingerprints (
            song_id, acoustid_id, fingerprint_text, fingerprint_raw,
            fingerprint_duration, algorithm_version, source,
            file_mtime, file_size, computed_at
         ) VALUES (?, ?, ?, ?, NULL, ?, 'tag', ?, ?, ?)
         ON CONFLICT(song_id) DO UPDATE SET
            acoustid_id = COALESCE(excluded.acoustid_id, song_fingerprints.acoustid_id),
            fingerprint_text = CASE
                WHEN song_fingerprints.source = 'computed' AND song_fingerprints.file_mtime = excluded.file_mtime
                THEN song_fingerprints.fingerprint_text
                ELSE COALESCE(excluded.fingerprint_text, song_fingerprints.fingerprint_text)
            END,
            fingerprint_raw = CASE
                WHEN song_fingerprints.source = 'computed' AND song_fingerprints.file_mtime = excluded.file_mtime
                THEN song_fingerprints.fingerprint_raw
                ELSE COALESCE(excluded.fingerprint_raw, song_fingerprints.fingerprint_raw)
            END,
            file_mtime = excluded.file_mtime,
            file_size = excluded.file_size,
            computed_at = excluded.computed_at",
    )
    .bind(song_id)
    .bind(clean_id)
    .bind(clean_fp)
    .bind(raw_blob)
    .bind(alg_ver)
    .bind(file_mtime)
    .bind(file_size)
    .bind(now)
    .execute(&mut **tx)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    Ok(())
}

/// 从音频已有标签极速提取出的声学指纹载荷。
pub(super) struct ExtractedTagFingerprint {
    pub(super) acoustid_id: Option<String>,
    pub(super) compressed_base64: String,
    pub(super) raw_subfingerprints: Vec<u32>,
    pub(super) algorithm_version: u8,
}

/// 将批量扫描/补算阶段从音频标签极速提取出的 `ACOUSTID_FINGERPRINT` 持久化到 SQLite（`source = 'tag'`）。
pub(super) async fn save_extracted_tag_fingerprint(
    pool: &SqlitePool,
    song_id: i64,
    extracted: &ExtractedTagFingerprint,
    file_mtime: i64,
    file_size: i64,
) -> MeloResult<()> {
    let now = crate::core::db::now_text();
    let raw_blob = encode_raw_fingerprint(&extracted.raw_subfingerprints);

    sqlx::query(
        "INSERT INTO song_fingerprints (
            song_id, acoustid_id, fingerprint_text, fingerprint_raw,
            fingerprint_duration, algorithm_version, source,
            file_mtime, file_size, computed_at
         ) VALUES (?, ?, ?, ?, NULL, ?, 'tag', ?, ?, ?)
         ON CONFLICT(song_id) DO UPDATE SET
            acoustid_id = COALESCE(excluded.acoustid_id, song_fingerprints.acoustid_id),
            fingerprint_text = excluded.fingerprint_text,
            fingerprint_raw = excluded.fingerprint_raw,
            algorithm_version = excluded.algorithm_version,
            source = 'tag',
            file_mtime = excluded.file_mtime,
            file_size = excluded.file_size,
            computed_at = excluded.computed_at",
    )
    .bind(song_id)
    .bind(extracted.acoustid_id.as_deref())
    .bind(&extracted.compressed_base64)
    .bind(raw_blob)
    .bind(i64::from(extracted.algorithm_version))
    .bind(file_mtime)
    .bind(file_size)
    .bind(&now)
    .execute(pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    Ok(())
}

/// 将纯 Rust 计算出的声学指纹持久化到 SQLite（保留或补全 `acoustid_id`）。
pub(super) async fn save_computed_fingerprint(
    pool: &SqlitePool,
    song_id: i64,
    acoustid_id: Option<&str>,
    computed: &ComputedFingerprint,
    file_mtime: i64,
    file_size: i64,
) -> MeloResult<()> {
    let now = crate::core::db::now_text();
    let raw_blob = encode_raw_fingerprint(&computed.raw_subfingerprints);

    sqlx::query(
        "INSERT INTO song_fingerprints (
            song_id, acoustid_id, fingerprint_text, fingerprint_raw,
            fingerprint_duration, algorithm_version, source,
            file_mtime, file_size, computed_at
         ) VALUES (?, ?, ?, ?, ?, ?, 'computed', ?, ?, ?)
         ON CONFLICT(song_id) DO UPDATE SET
            acoustid_id = COALESCE(excluded.acoustid_id, song_fingerprints.acoustid_id),
            fingerprint_text = excluded.fingerprint_text,
            fingerprint_raw = excluded.fingerprint_raw,
            fingerprint_duration = excluded.fingerprint_duration,
            algorithm_version = excluded.algorithm_version,
            source = 'computed',
            file_mtime = excluded.file_mtime,
            file_size = excluded.file_size,
            computed_at = excluded.computed_at",
    )
    .bind(song_id)
    .bind(acoustid_id)
    .bind(&computed.compressed_base64)
    .bind(raw_blob)
    .bind(computed.duration_seconds)
    .bind(i64::from(computed.algorithm_version))
    .bind(file_mtime)
    .bind(file_size)
    .bind(&now)
    .execute(pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    Ok(())
}

/// 查询当前曲库与指纹表的轻量版本指纹，用于判断进程内声学查重边缓存是否仍然有效。
async fn query_acoustic_cache_version(pool: &SqlitePool) -> MeloResult<AcousticCacheVersion> {
    let song_row = sqlx::query("SELECT COUNT(*) AS cnt, MAX(updated_at) AS max_u FROM songs")
        .fetch_one(pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    let fp_row = sqlx::query(
        "SELECT COUNT(*) AS cnt, MAX(computed_at) AS max_c
         FROM song_fingerprints
         WHERE fingerprint_raw IS NOT NULL",
    )
    .fetch_one(pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    let db_err = |err: sqlx::Error| MeloError::Message(err.to_string());
    Ok(AcousticCacheVersion {
        total_songs: song_row.try_get("cnt").map_err(db_err)?,
        fingerprinted_songs: fp_row.try_get("cnt").map_err(db_err)?,
        max_computed_at: fp_row.try_get("max_c").map_err(db_err)?,
        max_song_updated_at: song_row.try_get("max_u").map_err(db_err)?,
    })
}

/// 加载查重所需的曲目元数据行；`load_raw_blobs = false` 时跳过 SQLite 中庞大的 `fingerprint_raw` BLOB 列。
async fn load_duplicate_candidate_rows(
    pool: &SqlitePool,
    default_read_only: bool,
    load_raw_blobs: bool,
) -> MeloResult<Vec<DuplicateCandidateRow>> {
    let rows = sqlx::query(
        "SELECT
            s.id AS song_id,
            s.title,
            ar.name AS artist,
            al.title AS album,
            s.path,
            s.relative_path,
            s.root_id,
            lr.name AS root_name,
            COALESCE(lr.read_only, ?) AS read_only,
            s.format,
            s.bitrate,
            s.sample_rate,
            s.bit_depth,
            s.channels,
            s.duration_seconds,
            s.file_size,
            s.audio_hash,
            CASE WHEN EXISTS (
                SELECT 1 FROM artwork_refs aw
                WHERE aw.owner_kind = 'song' AND aw.owner_id = s.id AND aw.source_kind = 'embedded'
            ) THEN 1 ELSE 0 END AS has_embedded_artwork,
            CASE WHEN s.lyrics IS NOT NULL AND TRIM(s.lyrics) != '' THEN 1 ELSE 0 END AS has_lyrics,
            s.is_favorite,
            s.rating,
            COALESCE(pe.play_count, 0) AS play_count,
            sf.acoustid_id,
            sf.source AS fingerprint_source,
            CASE WHEN ? = 1 THEN sf.fingerprint_raw ELSE NULL END AS fingerprint_raw
         FROM songs s
         LEFT JOIN artists ar ON ar.id = s.artist_id
         LEFT JOIN albums al ON al.id = s.album_id
         LEFT JOIN library_roots lr ON lr.id = s.root_id
         LEFT JOIN song_fingerprints sf ON sf.song_id = s.id
         LEFT JOIN (
             SELECT song_id, COUNT(*) AS play_count
             FROM play_events
             WHERE effective_play = 1 AND song_id IS NOT NULL
             GROUP BY song_id
         ) pe ON pe.song_id = s.id
         ORDER BY s.id ASC",
    )
    .bind(if default_read_only { 1i64 } else { 0i64 })
    .bind(if load_raw_blobs { 1i64 } else { 0i64 })
    .fetch_all(pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    rows.into_iter()
        .map(|row| {
            let raw_blob: Option<Vec<u8>> = if load_raw_blobs {
                row.try_get("fingerprint_raw")?
            } else {
                None
            };
            Ok(DuplicateCandidateRow {
                song_id: row.try_get("song_id")?,
                title: row.try_get("title")?,
                artist: row.try_get("artist")?,
                album: row.try_get("album")?,
                path: row.try_get("path")?,
                relative_path: row.try_get("relative_path")?,
                root_id: row.try_get("root_id")?,
                root_name: row.try_get("root_name")?,
                read_only: row.try_get::<i64, _>("read_only")? != 0,
                format: row.try_get("format")?,
                bitrate: row.try_get("bitrate")?,
                sample_rate: row.try_get("sample_rate")?,
                bit_depth: row.try_get("bit_depth")?,
                channels: row.try_get("channels")?,
                duration_seconds: row.try_get("duration_seconds")?,
                file_size: row.try_get("file_size")?,
                audio_hash: row.try_get("audio_hash")?,
                has_embedded_artwork: row.try_get::<i64, _>("has_embedded_artwork")? != 0,
                has_lyrics: row.try_get::<i64, _>("has_lyrics")? != 0,
                is_favorite: row.try_get::<i64, _>("is_favorite")? != 0,
                rating: row.try_get("rating")?,
                play_count: row.try_get("play_count")?,
                acoustid_id: row.try_get("acoustid_id")?,
                fingerprint_source: row.try_get("fingerprint_source")?,
                raw_subfingerprints: raw_blob.map(|b| decode_raw_fingerprint(&b)),
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(|err| MeloError::Message(err.to_string()))
}

/// 执行曲库跨格式重复曲目检测并返回分组报告（无缓存直算版本，供 CLI/单测复用）。
///
/// # 参数
/// - `settings`：全局配置
/// - `min_similarity`：声学指纹相似度阈值（`0.70..=0.99`，默认 `0.90`）
/// - `include_dismissed`：是否包含用户已忽略的重复组
/// - `match_kind_filter`：可选按命中类型过滤
///
/// # 返回值
/// - `MeloResult<DuplicatesReport>`：分组重复曲目报告
pub async fn find_library_duplicates(
    settings: &Settings,
    min_similarity: f64,
    include_dismissed: bool,
    match_kind_filter: Option<DuplicateMatchKind>,
) -> MeloResult<DuplicatesReport> {
    find_library_duplicates_with_cache(
        settings,
        None,
        min_similarity,
        include_dismissed,
        match_kind_filter,
    )
    .await
}

/// 执行曲库跨格式查重并复用 `FingerprintManager` 中的进程内声学边缓存：
/// - 缓存命中时跳过 SQLite BLOB 读取与全库倒排桶计算，滑动阈值或切换筛选可在数毫秒内响应；
/// - 曲库歌曲或指纹表发生任何变更时缓存键自动失效并重算。
///
/// # 参数
/// - `settings`：全局配置
/// - `cache_manager`：可选的后台指纹管理器（挂载进程内声学边缓存）
/// - `min_similarity`：声学指纹相似度阈值（`0.70..=0.99`，默认 `0.90`）
/// - `include_dismissed`：是否包含用户已忽略的重复组
/// - `match_kind_filter`：可选按命中类型过滤
///
/// # 返回值
/// - `MeloResult<DuplicatesReport>`：分组重复曲目报告
pub async fn find_library_duplicates_with_cache(
    settings: &Settings,
    cache_manager: Option<&FingerprintManager>,
    min_similarity: f64,
    include_dismissed: bool,
    match_kind_filter: Option<DuplicateMatchKind>,
) -> MeloResult<DuplicatesReport> {
    let clamped_threshold = min_similarity.clamp(0.70, 0.99);
    let pool = connect(settings).await?;

    let dismissed_rows =
        sqlx::query_as::<_, (i64, i64)>("SELECT song_id_a, song_id_b FROM duplicate_dismissals")
            .fetch_all(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
    let dismissed_pairs: HashSet<(i64, i64)> = dismissed_rows
        .into_iter()
        .map(|(a, b)| canonical_pair(a, b))
        .collect();

    let version = if cache_manager.is_some() {
        Some(query_acoustic_cache_version(&pool).await?)
    } else {
        None
    };

    let repo = crate::domain::library::repository::LibraryRepository::new(settings.clone());
    let default_read_only = repo.effective_default_read_only_with_pool(&pool).await?;

    // 1. 尝试命中进程内声学边缓存（跳过 SQLite BLOB 读取与全库倒排索引）
    if let (Some(mgr), Some(ver)) = (cache_manager, version.as_ref())
        && let Some(cached_edges) = mgr.get_cached_acoustic_edges(ver, clamped_threshold)
    {
        let candidates = load_duplicate_candidate_rows(&pool, default_read_only, false).await?;
        let report = tokio::task::spawn_blocking(move || {
            assemble_duplicates_report_from_edges(
                &candidates,
                &dismissed_pairs,
                &cached_edges,
                clamped_threshold,
                include_dismissed,
                match_kind_filter,
            )
        })
        .await
        .map_err(|err| MeloError::Message(format!("duplicate_detection_join_failed: {err}")))?;
        return Ok(report);
    }

    // 2. 缓存未命中：全量读取 BLOB 并在 blocking 线程执行 22-bit 倒排索引精算，同时按缓存底线（0.75）写入缓存
    let candidates = load_duplicate_candidate_rows(&pool, default_read_only, true).await?;
    let compute_floor = if cache_manager.is_some() {
        clamped_threshold.min(ACOUSTIC_CACHE_FLOOR)
    } else {
        clamped_threshold
    };

    let (report, fresh_edges) = tokio::task::spawn_blocking(move || {
        // 先跑 20-bit 倒排索引得出 compute_floor 以上的所有声学边，顺手复用组装报告
        let empty_existing = HashMap::new();
        let idx_edges = compute_acoustic_edges_fast(&candidates, &empty_existing, compute_floor);
        let song_edges: Vec<(i64, i64, f64)> = idx_edges
            .into_iter()
            .map(|(ia, ib, sim)| {
                let (sa, sb) = canonical_pair(candidates[ia].song_id, candidates[ib].song_id);
                (sa, sb, sim)
            })
            .collect();
        let report = assemble_duplicates_report_from_edges(
            &candidates,
            &dismissed_pairs,
            &song_edges,
            clamped_threshold,
            include_dismissed,
            match_kind_filter,
        );
        (report, song_edges)
    })
    .await
    .map_err(|err| MeloError::Message(format!("duplicate_detection_join_failed: {err}")))?;

    if let (Some(mgr), Some(ver)) = (cache_manager, version) {
        mgr.store_cached_acoustic_edges(ver, compute_floor, fresh_edges);
    }

    Ok(report)
}
