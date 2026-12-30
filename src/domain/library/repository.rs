use std::collections::HashMap;
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use sqlx::{QueryBuilder, Row, Sqlite, SqliteConnection, SqlitePool};

use crate::core::config::settings::Settings;
use crate::core::db::connection::connect;
use crate::core::db::traits::LibraryStore;
use crate::core::error::{MeloError, MeloResult};
use crate::core::model::player::QueueItem;
use crate::domain::library::assets::{find_cover, find_sidecar_lyrics_path};
use crate::domain::library::lyrics::{
    parse_lyrics_timeline, plain_lyrics_from_raw, timed_lines_to_json,
};
use crate::domain::library::metadata::SongMetadata;
use crate::domain::library::query::{
    SortOrder, TrackSortBy, build_song_order_sql, build_song_search_sql,
};
use crate::domain::playlist::query::SmartQuery;

mod artwork;
mod overlays;
mod roots;
mod runtime_config;

pub use overlays::{
    LibraryEditPolicy, MetadataOverlayPatch, SongMetadataOverlayRecord,
    UpdateLibraryEditPolicyInput,
};
pub use runtime_config::{
    ConfigValueSource, ServerRuntimeConfig, ServerRuntimePaths, UpdateServerRuntimeConfigInput,
};

fn db_error(err: sqlx::Error) -> MeloError {
    MeloError::Message(err.to_string())
}

fn io_error(err: std::io::Error) -> MeloError {
    MeloError::Message(err.to_string())
}

/// 扫描后返回给调用方的歌曲摘要。
#[derive(Debug, Clone, sqlx::FromRow, serde::Serialize, serde::Deserialize, utoipa::ToSchema)]
pub struct SongRecord {
    /// 歌曲 ID。
    pub id: i64,
    /// 标题。
    pub title: String,
    /// 艺术家名（可能为空）。
    pub artist: Option<String>,
    /// 专辑名（可能为空）。
    #[serde(default)]
    pub album: Option<String>,
    /// 时长（秒）。
    pub duration_seconds: Option<f64>,
    /// 歌词文本。
    pub lyrics: Option<String>,
    /// 歌词来源类型。
    pub lyrics_source_kind: String,
    /// 是否加入「我喜欢的音乐」（纯 SQLite 持久化，与评分完全独立）。
    #[serde(default)]
    pub is_favorite: bool,
    /// 半星评分（`0..=10`，`0` 表示未评分，`1..=10` 对应 `0.5..=5.0` 星）。
    #[serde(default)]
    pub rating: u8,
    /// 加入时间（RFC3339；存量老曲库已由 migration 回填为文件修改时间）。
    #[serde(default)]
    pub added_at: String,
    /// 磁盘文件最后修改时间（Unix 秒时间戳）。
    #[serde(default)]
    pub file_mtime: i64,
    /// 相对曲库根路径（若已归属曲库根）。
    #[serde(default)]
    pub relative_path: Option<String>,
}

/// 视图级排序偏好持久化记录（保存在 SQLite `view_preferences` 表）。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, utoipa::ToSchema)]
pub struct ViewPreferenceRecord {
    /// 视图标识（如 `library`、`favorites`、`folders`、`playlist:VocaloidCN`）。
    pub view_key: String,
    /// 排序维度。
    pub sort_by: TrackSortBy,
    /// 排序方向。
    pub sort_order: SortOrder,
    /// 最近更新时间（RFC3339）。
    pub updated_at: String,
}

/// 单首歌曲的个人偏好状态（红心喜欢 + 半星评分，纯 SQLite 持久化）。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, utoipa::ToSchema)]
pub struct SongPreferenceRecord {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 是否红心喜欢。
    pub is_favorite: bool,
    /// 半星评分（`0..=10`，`0` 表示未评分）。
    pub rating: u8,
    /// 最近评分更新时间（RFC3339）。
    pub rated_at: Option<String>,
}

/// 艺术家摘要记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtistSummaryRecord {
    /// 艺术家 ID。
    pub id: i64,
    /// 艺术家名称。
    pub name: String,
    /// 艺人曲目总数。
    pub song_count: u64,
    /// 艺人名下专辑数。
    pub album_count: u64,
    /// 用于读取艺人代表封面的曲目 ID（优先选择已有封面记录的曲目）。
    pub cover_song_id: Option<i64>,
    /// 艺人曲目最近入库时间（RFC3339）。
    pub latest_added_at: Option<String>,
}

/// 单个艺术家详情（元信息 + 专辑列表 + 全部曲目列表）。
#[derive(Debug, Clone)]
pub struct ArtistDetailRecord {
    /// 艺术家摘要信息。
    pub artist: ArtistSummaryRecord,
    /// 该艺术家的专辑列表（按名称排序）。
    pub albums: Vec<AlbumSummaryRecord>,
    /// 该艺术家的全部曲目列表（按专辑/碟号/曲目号排序）。
    pub songs: Vec<SongRecord>,
}

/// 专辑摘要记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlbumSummaryRecord {
    /// 专辑 ID。
    pub id: i64,
    /// 专辑标题。
    pub title: String,
    /// 发行年份。
    pub year: Option<i32>,
    /// 专辑艺人（优先 `albums.album_artist_id`，缺失时回退首曲艺人）。
    pub artist: Option<String>,
    /// 专辑内曲目数。
    pub song_count: u64,
    /// 用于读取专辑真实封面的代表曲目 ID（优先选择已有封面记录的曲目）。
    pub cover_song_id: Option<i64>,
    /// 专辑内最新加入曲目的时间（RFC3339）。
    pub latest_added_at: Option<String>,
    /// 专辑内前 3 首曲目标题预览（按碟号/曲目号排序，供错落瀑布流视图零 N+1 展示）。
    pub preview_tracks: Vec<String>,
}

/// 单张专辑详情（元信息 + 按碟号/曲目号排序的曲目列表）。
#[derive(Debug, Clone)]
pub struct AlbumDetailRecord {
    /// 专辑摘要信息。
    pub album: AlbumSummaryRecord,
    /// 专辑内全部歌曲列表。
    pub songs: Vec<SongRecord>,
}

/// 曲库汇总统计记录。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LibraryStatsRecord {
    /// 歌曲总数。
    pub songs: u64,
    /// 艺术家总数。
    pub artists: u64,
    /// 专辑总数。
    pub albums: u64,
    /// 红心喜欢歌曲数。
    pub favorites: u64,
}

/// 构造曲目内容快照时所需的歌曲详情记录。
#[derive(Debug, Clone)]
pub struct TrackContentRecord {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 音频流稳定内容哈希（供桌面端离线缓存稳定键与跨搬迁统计归属）。
    pub audio_hash: Option<String>,
    /// 文件路径。
    pub path: String,
    /// 标题。
    pub title: String,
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
    /// 单曲发行年份（缺省回退专辑年份）。
    pub year: Option<i32>,
    /// 节拍速度（BPM）。
    pub bpm: Option<u32>,
    /// 语言。
    pub language: Option<String>,
    /// 主内容分组（`TIT1` / `GROUPING` / `©grp`）。
    pub grouping: Option<String>,
    /// 备注说明。
    pub comment: Option<String>,
    /// 作曲。
    pub composer: Option<String>,
    /// 作词。
    pub lyricist: Option<String>,
    /// 编曲。
    pub arranger: Option<String>,
    /// 是否合辑。
    pub compilation: bool,
    /// MusicBrainz 录音/曲目 UUID。
    pub musicbrainz_track_id: Option<String>,
    /// ISRC 国际标准录音代码。
    pub isrc: Option<String>,
    /// 是否存在尚未写回音频本体的基础元数据本地覆盖层。
    pub has_metadata_overlay: bool,
    /// 时长秒数。
    pub duration_seconds: Option<f64>,
    /// 原始歌词文本。
    pub lyrics: Option<String>,
    /// 歌词来源类型。
    pub lyrics_source_kind: String,
    /// 歌词来源路径（sidecar / overlay 时有值）。
    pub lyrics_source_path: Option<String>,
    /// 歌词格式。
    pub lyrics_format: Option<String>,
    /// 时间轴 JSON 缓存。
    pub timed_lines_json: Option<String>,
    /// 音频封装格式/扩展名（如 `flac`、`mp3`、`m4a`）。
    pub format: Option<String>,
    /// 音频码率（kbps）。
    pub bitrate: Option<u32>,
    /// 音频采样率（Hz）。
    pub sample_rate: Option<u32>,
    /// 文件修改时间戳。
    pub file_mtime: i64,
    /// 是否红心喜欢。
    pub is_favorite: bool,
    /// 半星评分（`0..=10`）。
    pub rating: u8,
    /// 最近评分时间。
    pub rated_at: Option<String>,
    /// 数据库更新时间文本。
    pub updated_at: String,
}

/// 封面引用记录。
#[derive(Debug, Clone)]
pub struct ArtworkRefRecord {
    /// 来源类型。
    pub source_kind: String,
    /// 来源路径。
    pub source_path: Option<String>,
    /// 缓存相对路径。
    pub cache_path: Option<String>,
    /// 内容哈希。
    pub hash: Option<String>,
    /// MIME。
    pub mime: Option<String>,
}

/// 曲库根目录注册记录（运行态真源位于 SQLite `library_roots` 表）。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, utoipa::ToSchema)]
pub struct LibraryRootRecord {
    /// 根目录 ID。
    pub id: i64,
    /// 规范化后的目录路径。
    pub path: String,
    /// 可选展示名称。
    pub name: Option<String>,
    /// 单目录只读保护开关。
    pub read_only: bool,
    /// 是否参与全库扫描。
    pub enabled: bool,
    /// 是否由 `config.toml` 的 `[[library.roots]]` 声明式同步而来。
    pub from_config: bool,
    /// 该目录下当前已索引歌曲数。
    pub song_count: u64,
    /// 最近一次扫描完成时间（RFC3339）。
    pub last_scanned_at: Option<String>,
    /// 最近一次扫描耗时（毫秒）。
    pub last_scan_duration_ms: Option<i64>,
    /// 最近一次扫描新增歌曲数。
    pub last_scan_added: u64,
    /// 最近一次扫描更新歌曲数。
    pub last_scan_updated: u64,
    /// 最近一次扫描增量跳过歌曲数。
    pub last_scan_skipped: u64,
    /// 最近一次扫描清理失效歌曲数。
    pub last_scan_pruned: u64,
    /// 最近一次扫描单曲失败数。
    pub last_scan_errors: u64,
    /// 最近一次扫描错误/告警摘要。
    pub last_scan_error_summary: Option<String>,
    /// 创建时间。
    pub created_at: String,
    /// 更新时间。
    pub updated_at: String,
}

/// 单首歌曲的文件指纹与稳定身份锚点（用于增量扫描跳过、回填与移动认亲）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SongFingerprint {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 数据库记录的文件字节大小。
    pub file_size: i64,
    /// 数据库记录的文件修改时间戳（秒）。
    pub file_mtime: i64,
    /// 音频和附属文件的复合指纹；迁移前的记录尚未计算。
    pub scan_fingerprint: Option<i64>,
    /// 归属曲库根目录 ID。
    pub root_id: Option<i64>,
    /// 相对根目录的 POSIX `/` 规范化路径。
    pub relative_path: Option<String>,
    /// 跳过标签头的音频本体快速指纹。
    pub audio_hash: Option<String>,
}

/// 写入或重定位歌曲时附带的稳定身份锚点。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SongIdentityAnchor {
    /// 归属曲库根目录 ID。
    pub root_id: Option<i64>,
    /// 相对根目录的 POSIX `/` 规范化路径。
    pub relative_path: Option<String>,
    /// 跳过标签头的音频本体快速指纹。
    pub audio_hash: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FileStats {
    pub size: i64,
    pub mtime: i64,
    pub fingerprint: i64,
}

/// 单次根目录扫描结束后的持久化统计更新。
#[derive(Debug, Clone, Default)]
pub struct RootScanStatsUpdate {
    /// 耗时（毫秒）。
    pub duration_ms: i64,
    /// 新增数。
    pub added: u64,
    /// 更新数。
    pub updated: u64,
    /// 增量跳过数。
    pub skipped: u64,
    /// 失效清理数。
    pub pruned: u64,
    /// 错误数。
    pub errors: u64,
    /// 简要错误或掉盘告警摘要。
    pub error_summary: Option<String>,
}

/// 面向媒体库持久化的 `sqlx` SQLite 仓储。
#[derive(Clone)]
pub struct LibraryRepository {
    settings: Settings,
}

impl LibraryRepository {
    /// 创建新的仓储对象。
    ///
    /// # 参数
    /// - `settings`：全局配置
    ///
    /// # 返回值
    /// - `Self`：仓储对象
    pub fn new(settings: Settings) -> Self {
        Self { settings }
    }

    /// 已持有 IMMEDIATE 写事务，查找和插入不会与其他扫描交叉。
    async fn ensure_artist(
        conn: &mut SqliteConnection,
        artist_name: Option<&str>,
    ) -> MeloResult<Option<i64>> {
        let Some(name) = artist_name.filter(|name| !name.is_empty()) else {
            return Ok(None);
        };
        if let Some(id) = sqlx::query_scalar("SELECT id FROM artists WHERE name = ?")
            .bind(name)
            .fetch_optional(&mut *conn)
            .await
            .map_err(db_error)?
        {
            return Ok(Some(id));
        }
        let now = crate::core::db::now_text();
        sqlx::query_scalar(
            "INSERT INTO artists (name, sort_name, search_name, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?) RETURNING id",
        )
        .bind(name)
        .bind(name)
        .bind(name.to_lowercase())
        .bind(&now)
        .bind(&now)
        .fetch_one(conn)
        .await
        .map(Some)
        .map_err(db_error)
    }

    /// 合辑优先使用专辑艺术家；IS 保留两侧 NULL 等值的语义。
    async fn ensure_album(
        conn: &mut SqliteConnection,
        metadata: &SongMetadata,
        artist_id: Option<i64>,
    ) -> MeloResult<Option<i64>> {
        let Some(title) = metadata.album.as_deref().filter(|s| !s.is_empty()) else {
            return Ok(None);
        };
        let album_artist = Self::ensure_artist(conn, metadata.album_artist.as_deref())
            .await?
            .or(artist_id);
        if let Some(id) = sqlx::query_scalar(
            "SELECT id FROM albums WHERE title = ? AND album_artist_id IS ? AND year IS ? LIMIT 1",
        )
        .bind(title)
        .bind(album_artist)
        .bind(metadata.year)
        .fetch_optional(&mut *conn)
        .await
        .map_err(db_error)?
        {
            return Ok(Some(id));
        }
        let now = crate::core::db::now_text();
        sqlx::query_scalar(
            "INSERT INTO albums (title, album_artist_id, year, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?) RETURNING id",
        )
        .bind(title)
        .bind(album_artist)
        .bind(metadata.year)
        .bind(&now)
        .bind(&now)
        .fetch_one(conn)
        .await
        .map(Some)
        .map_err(db_error)
    }

    /// 增量指纹包含音频、同名歌词及首选封面的纳秒时间、长度和名称。
    pub(crate) fn file_stats(path: &Path) -> MeloResult<FileStats> {
        use sha2::{Digest, Sha256};
        let audio = std::fs::symlink_metadata(path).map_err(io_error)?;
        if !audio.is_file() {
            return Err(MeloError::Message("audio_not_regular_file".into()));
        }
        let size = i64::try_from(audio.len()).map_err(|err| MeloError::Message(err.to_string()))?;
        let mut digest = Sha256::new();
        for candidate in [
            Some(path.to_path_buf()),
            find_sidecar_lyrics_path(path).map(|(p, _)| p),
            find_cover(path),
        ]
        .into_iter()
        .flatten()
        {
            let meta = if candidate == path {
                audio.clone()
            } else {
                match std::fs::symlink_metadata(&candidate) {
                    Ok(meta) if meta.is_file() => meta,
                    Ok(_) => continue,
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
                    Err(err) => return Err(io_error(err)),
                }
            };
            let nanos = meta
                .modified()
                .map_err(io_error)?
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let name_bytes = candidate
                .file_name()
                .unwrap_or_else(|| candidate.as_os_str())
                .as_encoded_bytes();
            digest.update(name_bytes);
            digest.update(meta.len().to_le_bytes());
            digest.update(nanos.to_le_bytes());
        }
        let mut fingerprint = [0; 8];
        fingerprint.copy_from_slice(&digest.finalize()[..8]);
        let mtime = audio
            .modified()
            .map_err(io_error)?
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        Ok(FileStats {
            size,
            mtime,
            fingerprint: i64::from_le_bytes(fingerprint),
        })
    }

    /// 将扫描到的歌曲写入或更新数据库。
    ///
    /// # 参数
    /// - `path`：音频文件路径
    /// - `metadata`：歌曲元数据
    /// - `lyrics_source_path`：歌词 sidecar 路径
    /// - `cover_path`：封面 sidecar 路径
    ///
    /// # 返回值
    /// - `MeloResult<i64>`：写入后的歌曲 ID
    pub async fn upsert_song(
        &self,
        path: &Path,
        metadata: &SongMetadata,
        lyrics_source_path: Option<&str>,
        cover_path: Option<&Path>,
    ) -> MeloResult<i64> {
        let pool = connect(&self.settings).await?;
        self.upsert_song_with_pool(&pool, path, metadata, lyrics_source_path, cover_path)
            .await
    }

    /// 复用已有连接池写入或更新单首歌曲，避免批量大曲库扫描反复建池。
    ///
    /// # 参数
    /// - `pool`：复用的 SQLite 连接池
    /// - `path`：音频文件路径
    /// - `metadata`：歌曲元数据
    /// - `lyrics_source_path`：歌词 sidecar 路径
    /// - `cover_path`：封面 sidecar 路径
    ///
    /// # 返回值
    /// - `MeloResult<i64>`：写入后的歌曲 ID
    pub async fn upsert_song_with_pool(
        &self,
        pool: &SqlitePool,
        path: &Path,
        metadata: &SongMetadata,
        lyrics_source_path: Option<&str>,
        cover_path: Option<&Path>,
    ) -> MeloResult<i64> {
        let fingerprint = Self::file_stats(path)?;
        let audio_hash = crate::domain::library::audio_hash::compute_audio_hash(path).ok();
        self.upsert_song_with_identity(
            pool,
            path,
            metadata,
            lyrics_source_path,
            cover_path,
            fingerprint,
            &SongIdentityAnchor {
                root_id: None,
                relative_path: None,
                audio_hash,
            },
        )
        .await
    }

    /// 兼容旧签名的单曲写入入口：自动补算音频体指纹并委托给 `upsert_song_with_identity`。
    pub(crate) async fn upsert_song_with_fingerprint(
        &self,
        pool: &SqlitePool,
        path: &Path,
        metadata: &SongMetadata,
        lyrics_source_path: Option<&str>,
        cover_path: Option<&Path>,
        fingerprint: FileStats,
    ) -> MeloResult<i64> {
        let audio_hash = crate::domain::library::audio_hash::compute_audio_hash(path).ok();
        self.upsert_song_with_identity(
            pool,
            path,
            metadata,
            lyrics_source_path,
            cover_path,
            fingerprint,
            &SongIdentityAnchor {
                root_id: None,
                relative_path: None,
                audio_hash,
            },
        )
        .await
    }

    /// 将读取时的指纹、稳定身份锚点与歌曲/封面引用一起原子提交。不得将新文件指纹写入旧元数据。
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn upsert_song_with_identity(
        &self,
        pool: &SqlitePool,
        path: &Path,
        metadata: &SongMetadata,
        lyrics_source_path: Option<&str>,
        cover_path: Option<&Path>,
        fingerprint: FileStats,
        identity: &SongIdentityAnchor,
    ) -> MeloResult<i64> {
        let stored = self.prepare_cover(metadata, cover_path).await?;

        let verify_path = path.to_owned();
        if tokio::task::spawn_blocking(move || Self::file_stats(&verify_path))
            .await
            .map_err(|err| MeloError::Message(err.to_string()))??
            != fingerprint
        {
            return Err(MeloError::Message("song_changed_during_scan".into()));
        }
        let path_text = path.to_string_lossy().into_owned();
        let now = crate::core::db::now_text();
        let lyrics_updated_at = metadata.lyrics.as_ref().map(|_| now.clone());
        let lyrics_plain = metadata.lyrics.as_deref().map(plain_lyrics_from_raw);
        let timed_lines_json = metadata.lyrics.as_ref().and_then(|raw| {
            let lines = parse_lyrics_timeline(raw);
            if lines.is_empty() {
                None
            } else {
                timed_lines_to_json(&lines).ok()
            }
        });

        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.map_err(db_error)?;
        // 若该曲目已有基础元数据本地覆盖层，扫描重索引时自动叠加保留，绝不冲掉用户修改。
        let effective_metadata =
            match Self::load_metadata_overlay_by_path(&mut tx, &path_text).await? {
                Some(overlay) if !overlay.is_empty() => {
                    std::borrow::Cow::Owned(Self::merge_scanned_with_overlay(metadata, &overlay))
                }
                _ => std::borrow::Cow::Borrowed(metadata),
            };
        let artist_id = Self::ensure_artist(&mut tx, effective_metadata.artist.as_deref()).await?;
        let album_id = Self::ensure_album(&mut tx, effective_metadata.as_ref(), artist_id).await?;
        let song_id = sqlx::query_scalar::<_, i64>(
                "INSERT INTO songs (
                    path, title, artist_id, album_id,
                    track_no, disc_no, duration_seconds, genre,
                    year, bpm, language, grouping, comment, composer, lyricist, arranger,
                    compilation, musicbrainz_track_id, isrc,
                    lyrics, lyrics_plain, lyrics_source_kind, lyrics_source_path,
                    lyrics_format, lyrics_updated_at, timed_lines_json,
                    format, bitrate, sample_rate, bit_depth, channels,
                    file_size, file_mtime, scan_fingerprint,
                    root_id, relative_path, audio_hash,
                    added_at, scanned_at, updated_at
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                ON CONFLICT(path) DO UPDATE SET
                    title=excluded.title, artist_id=excluded.artist_id, album_id=excluded.album_id,
                    track_no=excluded.track_no, disc_no=excluded.disc_no,
                    duration_seconds=excluded.duration_seconds, genre=excluded.genre,
                    year=COALESCE(excluded.year, songs.year),
                    bpm=COALESCE(excluded.bpm, songs.bpm),
                    language=COALESCE(excluded.language, songs.language),
                    grouping=COALESCE(excluded.grouping, songs.grouping),
                    comment=COALESCE(excluded.comment, songs.comment),
                    composer=COALESCE(excluded.composer, songs.composer),
                    lyricist=COALESCE(excluded.lyricist, songs.lyricist),
                    arranger=COALESCE(excluded.arranger, songs.arranger),
                    compilation=excluded.compilation,
                    musicbrainz_track_id=COALESCE(excluded.musicbrainz_track_id, songs.musicbrainz_track_id),
                    isrc=COALESCE(excluded.isrc, songs.isrc),
                    lyrics=CASE WHEN songs.lyrics_source_kind = 'overlay' THEN songs.lyrics ELSE excluded.lyrics END,
                    lyrics_plain=CASE WHEN songs.lyrics_source_kind = 'overlay' THEN songs.lyrics_plain ELSE excluded.lyrics_plain END,
                    lyrics_source_kind=CASE WHEN songs.lyrics_source_kind = 'overlay' THEN songs.lyrics_source_kind ELSE excluded.lyrics_source_kind END,
                    lyrics_source_path=CASE WHEN songs.lyrics_source_kind = 'overlay' THEN songs.lyrics_source_path ELSE excluded.lyrics_source_path END,
                    lyrics_format=CASE WHEN songs.lyrics_source_kind = 'overlay' THEN songs.lyrics_format ELSE excluded.lyrics_format END,
                    lyrics_updated_at=CASE WHEN songs.lyrics_source_kind = 'overlay' THEN songs.lyrics_updated_at ELSE excluded.lyrics_updated_at END,
                    timed_lines_json=CASE WHEN songs.lyrics_source_kind = 'overlay' THEN songs.timed_lines_json ELSE excluded.timed_lines_json END,
                    format=excluded.format, bitrate=excluded.bitrate, sample_rate=excluded.sample_rate,
                    bit_depth=excluded.bit_depth, channels=excluded.channels, file_size=excluded.file_size,
                    file_mtime=excluded.file_mtime, scan_fingerprint=excluded.scan_fingerprint,
                    root_id=COALESCE(excluded.root_id, songs.root_id),
                    relative_path=COALESCE(excluded.relative_path, songs.relative_path),
                    audio_hash=COALESCE(excluded.audio_hash, songs.audio_hash),
                    scanned_at=excluded.scanned_at, updated_at=excluded.updated_at
                RETURNING id",
            )
            .bind(&path_text)
            .bind(&effective_metadata.title)
            .bind(artist_id)
            .bind(album_id)
            .bind(effective_metadata.track_no.map(i64::from))
            .bind(effective_metadata.disc_no.map(i64::from))
            .bind(effective_metadata.duration_seconds)
            .bind(&effective_metadata.genre)
            .bind(effective_metadata.year.map(i64::from))
            .bind(effective_metadata.bpm.map(i64::from))
            .bind(&effective_metadata.language)
            .bind(&effective_metadata.grouping)
            .bind(&effective_metadata.comment)
            .bind(&effective_metadata.composer)
            .bind(&effective_metadata.lyricist)
            .bind(&effective_metadata.arranger)
            .bind(if effective_metadata.compilation { 1i64 } else { 0i64 })
            .bind(&effective_metadata.musicbrainz_track_id)
            .bind(&effective_metadata.isrc)
            .bind(&effective_metadata.lyrics)
            .bind(&lyrics_plain)
            .bind(effective_metadata.lyrics_source_kind.as_str())
            .bind(lyrics_source_path)
            .bind(&effective_metadata.lyrics_format)
            .bind(&lyrics_updated_at)
            .bind(&timed_lines_json)
            .bind(&effective_metadata.format)
            .bind(effective_metadata.bitrate.map(i64::from))
            .bind(effective_metadata.sample_rate.map(i64::from))
            .bind(effective_metadata.bit_depth.map(i64::from))
            .bind(effective_metadata.channels.map(i64::from))
            .bind(fingerprint.size)
            .bind(fingerprint.mtime)
            .bind(fingerprint.fingerprint)
            .bind(identity.root_id)
            .bind(&identity.relative_path)
            .bind(&identity.audio_hash)
            .bind(&now)
            .bind(&now)
            .bind(&now)
            .fetch_one(&mut *tx).await.map_err(db_error)?;
        Self::replace_artwork_ref(&mut tx, song_id, cover_path, stored).await?;
        crate::domain::library::fingerprint::upsert_tag_fingerprint_in_tx(
            &mut tx,
            song_id,
            effective_metadata.acoustid_id.as_deref(),
            effective_metadata.acoustid_fingerprint.as_deref(),
            fingerprint.size,
            fingerprint.mtime,
            &now,
        )
        .await?;
        if !effective_metadata.embedded_tags.is_empty() {
            crate::domain::library::tags::sync_embedded_tags_in_tx(
                &mut tx,
                song_id,
                &effective_metadata.embedded_tags,
                &now,
            )
            .await?;
        }
        if !effective_metadata.embedded_custom_fields.is_empty() {
            crate::domain::library::tags::sync_embedded_custom_fields_in_tx(
                &mut tx,
                song_id,
                &effective_metadata.embedded_custom_fields,
                &now,
            )
            .await?;
        }
        tx.commit().await.map_err(db_error)?;
        Ok(song_id)
    }

    /// 批量轻量回填存量歌曲的 `root_id` / `relative_path` / `audio_hash`（不重读元数据）。
    ///
    /// # 参数
    /// - `pool`：复用的 SQLite 连接池
    /// - `updates`：`(song_id, identity)` 批量清单
    ///
    /// # 返回值
    /// - `MeloResult<u64>`：更新行数
    pub(crate) async fn backfill_song_identities(
        &self,
        pool: &SqlitePool,
        updates: &[(i64, SongIdentityAnchor)],
    ) -> MeloResult<u64> {
        if updates.is_empty() {
            return Ok(0);
        }
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.map_err(db_error)?;
        let mut updated = 0u64;
        for (song_id, identity) in updates {
            let res = sqlx::query(
                "UPDATE songs
                 SET root_id = COALESCE(?, root_id),
                     relative_path = COALESCE(?, relative_path),
                     audio_hash = COALESCE(?, audio_hash)
                 WHERE id = ?",
            )
            .bind(identity.root_id)
            .bind(&identity.relative_path)
            .bind(&identity.audio_hash)
            .bind(*song_id)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
            updated = updated.saturating_add(res.rows_affected());
        }
        tx.commit().await.map_err(db_error)?;
        Ok(updated)
    }

    /// 扫描认亲后原地更新已移动/重命名歌曲的路径与指纹，完整保留原 `songs.id` 及全部外键关联。
    ///
    /// # 参数
    /// - `pool`：复用的 SQLite 连接池
    /// - `song_id`：被认亲的原歌曲 ID
    /// - `new_path`：新磁盘路径
    /// - `identity`：更新后的根目录、相对路径与音频体指纹
    /// - `stats`：新路径的文件元信息与复合指纹
    /// - `keep_fingerprint`：若为 `true` 则同步更新 `scan_fingerprint` 跳过重读；若文件本身也发生修改则传 `false` 供后续原地刷新元数据
    ///
    /// # 返回值
    /// - `MeloResult<()>`：重定位结果
    pub(crate) async fn relocate_song(
        &self,
        pool: &SqlitePool,
        song_id: i64,
        new_path: &Path,
        identity: &SongIdentityAnchor,
        stats: FileStats,
        keep_fingerprint: bool,
    ) -> MeloResult<()> {
        let new_path_text = new_path.to_string_lossy().into_owned();
        let now = crate::core::db::now_text();
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.map_err(db_error)?;
        sqlx::query(
            "UPDATE songs
             SET path = ?,
                 root_id = COALESCE(?, root_id),
                 relative_path = COALESCE(?, relative_path),
                 audio_hash = COALESCE(?, audio_hash),
                 file_size = ?,
                 file_mtime = ?,
                 scan_fingerprint = CASE WHEN ? THEN ? ELSE NULL END,
                 scanned_at = ?,
                 updated_at = ?
             WHERE id = ?",
        )
        .bind(&new_path_text)
        .bind(identity.root_id)
        .bind(&identity.relative_path)
        .bind(&identity.audio_hash)
        .bind(stats.size)
        .bind(stats.mtime)
        .bind(keep_fingerprint)
        .bind(stats.fingerprint)
        .bind(&now)
        .bind(&now)
        .bind(song_id)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(())
    }

    /// 按 `audio_hash` 查找候选歌曲（用于跨根目录移动认亲：仅由调用方校验旧路径确实已从磁盘消失后才重定位）。
    ///
    /// # 参数
    /// - `pool`：复用的 SQLite 连接池
    /// - `audio_hash`：音频本体指纹
    ///
    /// # 返回值
    /// - `MeloResult<Vec<(i64, String, i64, i64)>>`：`(song_id, path, file_size, file_mtime)` 列表
    pub(crate) async fn find_songs_by_audio_hash(
        &self,
        pool: &SqlitePool,
        audio_hash: &str,
    ) -> MeloResult<Vec<(i64, String, i64, i64)>> {
        sqlx::query_as::<_, (i64, String, i64, i64)>(
            "SELECT id, path, file_size, file_mtime FROM songs WHERE audio_hash = ? ORDER BY id ASC",
        )
        .bind(audio_hash)
        .fetch_all(pool)
        .await
        .map_err(db_error)
    }

    /// 列出全部歌曲摘要（单次 JOIN 查询，无 N+1）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<Vec<SongRecord>>`：歌曲列表
    pub async fn list_songs(&self) -> MeloResult<Vec<SongRecord>> {
        let pool = connect(&self.settings).await?;
        let rows = sqlx::query(
            "SELECT songs.id, songs.title, songs.lyrics, songs.lyrics_source_kind,
                    songs.duration_seconds, artists.name AS artist, albums.title AS album,
                    songs.is_favorite, songs.rating, songs.added_at, songs.file_mtime,
                    songs.relative_path
             FROM songs
             LEFT JOIN artists ON artists.id = songs.artist_id
             LEFT JOIN albums ON albums.id = songs.album_id
             ORDER BY songs.id ASC",
        )
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        rows.into_iter()
            .map(|row| {
                Ok(SongRecord {
                    id: row.try_get("id")?,
                    title: row.try_get("title")?,
                    artist: row.try_get("artist")?,
                    album: row.try_get("album")?,
                    duration_seconds: row.try_get("duration_seconds")?,
                    lyrics: row.try_get("lyrics")?,
                    lyrics_source_kind: row.try_get("lyrics_source_kind")?,
                    is_favorite: row.try_get::<i64, _>("is_favorite")? != 0,
                    rating: u8::try_from(row.try_get::<i64, _>("rating")?).unwrap_or(0),
                    added_at: row.try_get("added_at")?,
                    file_mtime: row.try_get("file_mtime")?,
                    relative_path: row.try_get("relative_path")?,
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()
            .map_err(|err| MeloError::Message(err.to_string()))
    }

    /// 列出全部有曲目的艺术家摘要（聚合曲目数、专辑数、代表封面曲目 ID 与最近加入时间）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<Vec<ArtistSummaryRecord>>`：艺术家聚合列表
    pub async fn list_artists(&self) -> MeloResult<Vec<ArtistSummaryRecord>> {
        let pool = connect(&self.settings).await?;
        let rows = sqlx::query(
            "SELECT a.id, a.name,
                    COUNT(DISTINCT s.id) AS song_count,
                    COUNT(DISTINCT s.album_id) AS album_count,
                    COALESCE(
                        MAX(CASE WHEN ar.id IS NOT NULL THEN s.id END),
                        MIN(s.id)
                    ) AS cover_song_id,
                    MAX(s.added_at) AS latest_added_at
             FROM artists a
             JOIN songs s ON s.artist_id = a.id
             LEFT JOIN artwork_refs ar ON ar.owner_kind = 'song' AND ar.owner_id = s.id
             GROUP BY a.id
             HAVING COUNT(s.id) > 0
             ORDER BY LOWER(a.name) ASC, a.id ASC",
        )
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        rows.into_iter()
            .map(|row| {
                Ok(ArtistSummaryRecord {
                    id: row.try_get("id")?,
                    name: row.try_get("name")?,
                    song_count: row.try_get::<i64, _>("song_count")? as u64,
                    album_count: row.try_get::<i64, _>("album_count")? as u64,
                    cover_song_id: row.try_get("cover_song_id")?,
                    latest_added_at: row.try_get("latest_added_at")?,
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()
            .map_err(|err| MeloError::Message(err.to_string()))
    }

    /// 按艺术家 ID 查询单艺人详情（聚合元信息 + 该艺人的专辑列表 + 全部曲目列表）。
    ///
    /// # 参数
    /// - `artist_id`：艺术家主键 ID
    ///
    /// # 返回值
    /// - `MeloResult<Option<ArtistDetailRecord>>`：命中时返回艺人详情、专辑与曲目清单
    pub async fn artist_detail(&self, artist_id: i64) -> MeloResult<Option<ArtistDetailRecord>> {
        let pool = connect(&self.settings).await?;
        let header = sqlx::query(
            "SELECT a.id, a.name,
                    COUNT(DISTINCT s.id) AS song_count,
                    COUNT(DISTINCT s.album_id) AS album_count,
                    COALESCE(
                        MAX(CASE WHEN ar.id IS NOT NULL THEN s.id END),
                        MIN(s.id)
                    ) AS cover_song_id,
                    MAX(s.added_at) AS latest_added_at
             FROM artists a
             LEFT JOIN songs s ON s.artist_id = a.id
             LEFT JOIN artwork_refs ar ON ar.owner_kind = 'song' AND ar.owner_id = s.id
             WHERE a.id = ?
             GROUP BY a.id",
        )
        .bind(artist_id)
        .fetch_optional(&pool)
        .await
        .map_err(db_error)?;

        let Some(row) = header else {
            return Ok(None);
        };

        let artist = ArtistSummaryRecord {
            id: row.try_get("id").map_err(db_error)?,
            name: row.try_get("name").map_err(db_error)?,
            song_count: row.try_get::<i64, _>("song_count").map_err(db_error)? as u64,
            album_count: row.try_get::<i64, _>("album_count").map_err(db_error)? as u64,
            cover_song_id: row.try_get("cover_song_id").map_err(db_error)?,
            latest_added_at: row.try_get("latest_added_at").map_err(db_error)?,
        };

        let album_rows = sqlx::query(
            "SELECT al.id, al.title, al.year,
                    COALESCE(aa.name, MIN(sa.name)) AS artist,
                    COUNT(DISTINCT s.id) AS song_count,
                    COALESCE(
                        MAX(CASE WHEN ar.id IS NOT NULL THEN s.id END),
                        MIN(s.id)
                    ) AS cover_song_id,
                    MAX(s.added_at) AS latest_added_at
             FROM albums al
             JOIN songs s ON s.album_id = al.id
             LEFT JOIN artists aa ON aa.id = al.album_artist_id
             LEFT JOIN artists sa ON sa.id = s.artist_id
             LEFT JOIN artwork_refs ar ON ar.owner_kind = 'song' AND ar.owner_id = s.id
             WHERE s.artist_id = ?
             GROUP BY al.id
             ORDER BY COALESCE(al.year, 0) DESC, LOWER(al.title) ASC, al.id ASC",
        )
        .bind(artist_id)
        .fetch_all(&pool)
        .await
        .map_err(db_error)?;

        let albums = album_rows
            .into_iter()
            .map(|arow| {
                Ok(AlbumSummaryRecord {
                    id: arow.try_get("id")?,
                    title: arow.try_get("title")?,
                    year: arow.try_get("year")?,
                    artist: arow.try_get("artist")?,
                    song_count: arow.try_get::<i64, _>("song_count")? as u64,
                    cover_song_id: arow.try_get("cover_song_id")?,
                    latest_added_at: arow.try_get("latest_added_at")?,
                    preview_tracks: Vec::new(),
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()
            .map_err(db_error)?;

        let songs: Vec<SongRecord> = sqlx::query_as(
            "SELECT songs.id, songs.title, NULL AS lyrics, songs.lyrics_source_kind,
                    songs.duration_seconds, artists.name AS artist, albums.title AS album,
                    songs.is_favorite, songs.rating, songs.added_at, songs.file_mtime,
                    songs.relative_path
             FROM songs
             LEFT JOIN artists ON artists.id = songs.artist_id
             LEFT JOIN albums ON albums.id = songs.album_id
             WHERE songs.artist_id = ?
             ORDER BY LOWER(COALESCE(albums.title, '')) ASC,
                      COALESCE(songs.disc_no, 1) ASC,
                      COALESCE(songs.track_no, 99999) ASC,
                      songs.id ASC",
        )
        .bind(artist_id)
        .fetch_all(&pool)
        .await
        .map_err(db_error)?;

        Ok(Some(ArtistDetailRecord {
            artist,
            albums,
            songs,
        }))
    }

    /// 列出全部专辑摘要（聚合艺人、曲目数、封面代表曲目 ID 与最近加入时间）。
    pub async fn list_albums(&self) -> MeloResult<Vec<AlbumSummaryRecord>> {
        let pool = connect(&self.settings).await?;
        let rows = sqlx::query(
            "SELECT al.id, al.title, al.year,
                    COALESCE(aa.name, MIN(sa.name)) AS artist,
                    COUNT(s.id) AS song_count,
                    COALESCE(
                        MAX(CASE WHEN ar.id IS NOT NULL THEN s.id END),
                        MIN(s.id)
                    ) AS cover_song_id,
                    MAX(s.added_at) AS latest_added_at
             FROM albums al
             LEFT JOIN artists aa ON aa.id = al.album_artist_id
             LEFT JOIN songs s ON s.album_id = al.id
             LEFT JOIN artists sa ON sa.id = s.artist_id
             LEFT JOIN artwork_refs ar ON ar.owner_kind = 'song' AND ar.owner_id = s.id
             GROUP BY al.id
             HAVING COUNT(s.id) > 0
             ORDER BY LOWER(al.title) ASC, al.id ASC",
        )
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        let preview_rows = sqlx::query(
            "SELECT album_id, title FROM (
                 SELECT album_id, title,
                        ROW_NUMBER() OVER (
                            PARTITION BY album_id
                            ORDER BY COALESCE(disc_no, 1) ASC, COALESCE(track_no, 99999) ASC, id ASC
                        ) AS rn
                 FROM songs
                 WHERE album_id IS NOT NULL
             )
             WHERE rn <= 3
             ORDER BY album_id ASC, rn ASC",
        )
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        let mut previews_by_album: std::collections::HashMap<i64, Vec<String>> =
            std::collections::HashMap::new();
        for prow in preview_rows {
            let album_id: i64 = prow
                .try_get("album_id")
                .map_err(|err| MeloError::Message(err.to_string()))?;
            let title: String = prow
                .try_get("title")
                .map_err(|err| MeloError::Message(err.to_string()))?;
            previews_by_album.entry(album_id).or_default().push(title);
        }

        rows.into_iter()
            .map(|row| {
                let id: i64 = row.try_get("id")?;
                Ok(AlbumSummaryRecord {
                    id,
                    title: row.try_get("title")?,
                    year: row.try_get("year")?,
                    artist: row.try_get("artist")?,
                    song_count: row.try_get::<i64, _>("song_count")? as u64,
                    cover_song_id: row.try_get("cover_song_id")?,
                    latest_added_at: row.try_get("latest_added_at")?,
                    preview_tracks: previews_by_album.remove(&id).unwrap_or_default(),
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()
            .map_err(|err| MeloError::Message(err.to_string()))
    }

    /// 按专辑 ID 查询专辑详情与按碟号/曲目号排序的曲目列表。
    ///
    /// # 参数
    /// - `album_id`：专辑主键 ID
    ///
    /// # 返回值
    /// - `MeloResult<Option<AlbumDetailRecord>>`：命中时返回专辑元信息与歌曲清单
    pub async fn album_detail(&self, album_id: i64) -> MeloResult<Option<AlbumDetailRecord>> {
        let pool = connect(&self.settings).await?;
        let header = sqlx::query(
            "SELECT al.id, al.title, al.year,
                    COALESCE(aa.name, MIN(sa.name)) AS artist,
                    COUNT(s.id) AS song_count,
                    COALESCE(
                        MAX(CASE WHEN ar.id IS NOT NULL THEN s.id END),
                        MIN(s.id)
                    ) AS cover_song_id,
                    MAX(s.added_at) AS latest_added_at
             FROM albums al
             LEFT JOIN artists aa ON aa.id = al.album_artist_id
             LEFT JOIN songs s ON s.album_id = al.id
             LEFT JOIN artists sa ON sa.id = s.artist_id
             LEFT JOIN artwork_refs ar ON ar.owner_kind = 'song' AND ar.owner_id = s.id
             WHERE al.id = ?
             GROUP BY al.id",
        )
        .bind(album_id)
        .fetch_optional(&pool)
        .await
        .map_err(db_error)?;

        let Some(row) = header else {
            return Ok(None);
        };
        let songs: Vec<SongRecord> = sqlx::query_as(
            "SELECT songs.id, songs.title, NULL AS lyrics, songs.lyrics_source_kind,
                    songs.duration_seconds, artists.name AS artist, albums.title AS album,
                    songs.is_favorite, songs.rating, songs.added_at, songs.file_mtime,
                    songs.relative_path
             FROM songs
             LEFT JOIN artists ON artists.id = songs.artist_id
             LEFT JOIN albums ON albums.id = songs.album_id
             WHERE songs.album_id = ?
             ORDER BY COALESCE(songs.disc_no, 1) ASC, COALESCE(songs.track_no, 99999) ASC, songs.id ASC",
        )
        .bind(album_id)
        .fetch_all(&pool)
        .await
        .map_err(db_error)?;

        let preview_tracks = songs.iter().take(3).map(|s| s.title.clone()).collect();
        let album = AlbumSummaryRecord {
            id: row.try_get("id").map_err(db_error)?,
            title: row.try_get("title").map_err(db_error)?,
            year: row.try_get("year").map_err(db_error)?,
            artist: row.try_get("artist").map_err(db_error)?,
            song_count: row.try_get::<i64, _>("song_count").map_err(db_error)? as u64,
            cover_song_id: row.try_get("cover_song_id").map_err(db_error)?,
            latest_added_at: row.try_get("latest_added_at").map_err(db_error)?,
            preview_tracks,
        };

        Ok(Some(AlbumDetailRecord { album, songs }))
    }

    /// 查询曲库汇总统计。
    pub async fn library_stats(&self) -> MeloResult<LibraryStatsRecord> {
        let pool = connect(&self.settings).await?;
        let songs = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM songs")
            .fetch_one(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))? as u64;
        let artists = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM artists")
            .fetch_one(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))? as u64;
        let albums = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM albums")
            .fetch_one(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))? as u64;
        let favorites =
            sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM songs WHERE is_favorite != 0")
                .fetch_one(&pool)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))? as u64;

        Ok(LibraryStatsRecord {
            songs,
            artists,
            albums,
            favorites,
        })
    }

    /// 按文件路径顺序返回对应歌曲 ID。按块查询避免超过 SQLite 参数上限。
    pub async fn song_ids_by_paths(&self, paths: &[PathBuf]) -> MeloResult<Vec<i64>> {
        let pool = connect(&self.settings).await?;
        let mut ids = HashMap::new();
        for chunk in paths.chunks(400) {
            let mut query =
                QueryBuilder::<Sqlite>::new("SELECT path, id FROM songs WHERE path IN (");
            let mut args = query.separated(",");
            for path in chunk {
                args.push_bind(path.to_string_lossy().into_owned());
            }
            query.push(")");
            ids.extend(
                query
                    .build_query_as::<(String, i64)>()
                    .fetch_all(&pool)
                    .await
                    .map_err(db_error)?,
            );
        }
        paths
            .iter()
            .map(|path| {
                let key = path.to_string_lossy();
                ids.get(key.as_ref())
                    .copied()
                    .ok_or_else(|| MeloError::Message(format!("未找到歌曲: {key}")))
            })
            .collect()
    }

    /// 分块查找队列数据。按原请求重组，保留顺序和重复歌曲。
    pub async fn queue_items_by_song_ids(&self, song_ids: &[i64]) -> MeloResult<Vec<QueueItem>> {
        let pool = connect(&self.settings).await?;
        let mut items = HashMap::new();
        for chunk in song_ids.chunks(400) {
            let mut query = QueryBuilder::<Sqlite>::new(
                "SELECT id, path, title, duration_seconds FROM songs WHERE id IN (",
            );
            let mut args = query.separated(",");
            for id in chunk {
                args.push_bind(*id);
            }
            query.push(")");
            for (song_id, path, title, duration_seconds) in query
                .build_query_as::<(i64, String, String, Option<f64>)>()
                .fetch_all(&pool)
                .await
                .map_err(db_error)?
            {
                items.insert(
                    song_id,
                    QueueItem {
                        song_id,
                        path,
                        title,
                        duration_seconds,
                    },
                );
            }
        }
        song_ids
            .iter()
            .map(|id| items.get(id).cloned().ok_or(MeloError::SongNotFound(*id)))
            .collect()
    }

    /// 按主键读取单曲，供 TUI 和导入结果复用。
    pub async fn song_by_id(&self, song_id: i64) -> MeloResult<Option<SongRecord>> {
        let pool = connect(&self.settings).await?;
        sqlx::query_as(
            "SELECT songs.id, songs.title, songs.lyrics, songs.lyrics_source_kind,
            songs.duration_seconds, artists.name AS artist, albums.title AS album,
            songs.is_favorite, songs.rating, songs.added_at, songs.file_mtime,
            songs.relative_path
            FROM songs
            LEFT JOIN artists ON artists.id = songs.artist_id
            LEFT JOIN albums ON albums.id = songs.album_id
            WHERE songs.id = ?",
        )
        .bind(song_id)
        .fetch_optional(&pool)
        .await
        .map_err(db_error)
    }

    /// 按歌曲 ID 读取曲目内容快照所需的歌曲详情（单次 JOIN）。
    pub async fn track_content(&self, song_id: i64) -> MeloResult<Option<TrackContentRecord>> {
        let pool = connect(&self.settings).await?;
        let row = sqlx::query(
            "SELECT s.id, s.audio_hash, s.path, s.title, a.name AS artist, al.title AS album,
                    s.genre, s.track_no, s.disc_no,
                    COALESCE(s.year, al.year) AS effective_year, s.bpm, s.language, s.grouping,
                    s.comment, s.composer, s.lyricist, s.arranger, s.compilation,
                    s.musicbrainz_track_id, s.isrc,
                    CASE WHEN mo.song_id IS NOT NULL THEN 1 ELSE 0 END AS has_metadata_overlay,
                    s.duration_seconds, s.lyrics, s.lyrics_source_kind, s.lyrics_source_path,
                    s.lyrics_format, s.timed_lines_json, s.format, s.bitrate, s.sample_rate,
                    s.file_mtime, s.is_favorite, s.rating, s.rated_at, s.updated_at
             FROM songs s
             LEFT JOIN artists a ON a.id = s.artist_id
             LEFT JOIN albums al ON al.id = s.album_id
             LEFT JOIN song_metadata_overlays mo ON mo.song_id = s.id
             WHERE s.id = ?
             LIMIT 1",
        )
        .bind(song_id)
        .fetch_optional(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        row.map(|row| {
            Ok(TrackContentRecord {
                song_id: row.try_get("id")?,
                audio_hash: row.try_get("audio_hash")?,
                path: row.try_get("path")?,
                title: row.try_get("title")?,
                artist: row.try_get("artist")?,
                album: row.try_get("album")?,
                genre: row.try_get("genre")?,
                track_no: row
                    .try_get::<Option<i64>, _>("track_no")?
                    .and_then(|v| u32::try_from(v).ok()),
                disc_no: row
                    .try_get::<Option<i64>, _>("disc_no")?
                    .and_then(|v| u32::try_from(v).ok()),
                year: row
                    .try_get::<Option<i64>, _>("effective_year")?
                    .and_then(|v| i32::try_from(v).ok()),
                bpm: row
                    .try_get::<Option<i64>, _>("bpm")?
                    .and_then(|v| u32::try_from(v).ok()),
                language: row.try_get("language")?,
                grouping: row.try_get("grouping")?,
                comment: row.try_get("comment")?,
                composer: row.try_get("composer")?,
                lyricist: row.try_get("lyricist")?,
                arranger: row.try_get("arranger")?,
                compilation: row.try_get::<i64, _>("compilation")? != 0,
                musicbrainz_track_id: row.try_get("musicbrainz_track_id")?,
                isrc: row.try_get("isrc")?,
                has_metadata_overlay: row.try_get::<i64, _>("has_metadata_overlay")? != 0,
                duration_seconds: row.try_get("duration_seconds")?,
                lyrics: row.try_get("lyrics")?,
                lyrics_source_kind: row.try_get("lyrics_source_kind")?,
                lyrics_source_path: row.try_get("lyrics_source_path")?,
                lyrics_format: row.try_get("lyrics_format")?,
                timed_lines_json: row.try_get("timed_lines_json")?,
                format: row.try_get("format")?,
                bitrate: row
                    .try_get::<Option<i64>, _>("bitrate")?
                    .and_then(|v| u32::try_from(v).ok()),
                sample_rate: row
                    .try_get::<Option<i64>, _>("sample_rate")?
                    .and_then(|v| u32::try_from(v).ok()),
                file_mtime: row.try_get("file_mtime")?,
                is_favorite: row.try_get::<i64, _>("is_favorite")? != 0,
                rating: u8::try_from(row.try_get::<i64, _>("rating")?).unwrap_or(0),
                rated_at: row.try_get("rated_at")?,
                updated_at: row.try_get("updated_at")?,
            })
        })
        .transpose()
        .map_err(|err: sqlx::Error| MeloError::Message(err.to_string()))
    }

    /// 更新单首歌曲的个人偏好（红心喜欢与半星评分完全独立，仅持久化至 SQLite，不受只读曲库保护拦截）。
    ///
    /// # 参数
    /// - `song_id`：歌曲 ID
    /// - `is_favorite`：可选更新红心状态
    /// - `rating`：可选更新半星评分（`0..=10`，`0` 清除评分）
    ///
    /// # 返回值
    /// - `MeloResult<SongPreferenceRecord>`：更新后的偏好快照
    pub async fn update_song_preference(
        &self,
        song_id: i64,
        is_favorite: Option<bool>,
        rating: Option<u8>,
    ) -> MeloResult<SongPreferenceRecord> {
        if let Some(r) = rating
            && r > 10
        {
            return Err(MeloError::Message("invalid_song_rating".to_string()));
        }
        let pool = connect(&self.settings).await?;
        let now = crate::core::db::now_text();
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.map_err(db_error)?;
        let rating_changed = rating.is_some();
        let next_rated_at = match rating {
            Some(0) => None,
            Some(_) => Some(now.clone()),
            None => None,
        };
        let res = sqlx::query(
            "UPDATE songs
             SET is_favorite = COALESCE(?, is_favorite),
                 rating = COALESCE(?, rating),
                 rated_at = CASE WHEN ? THEN ? ELSE rated_at END,
                 updated_at = ?
             WHERE id = ?",
        )
        .bind(is_favorite.map(i64::from))
        .bind(rating.map(i64::from))
        .bind(rating_changed)
        .bind(next_rated_at)
        .bind(&now)
        .bind(song_id)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;

        if res.rows_affected() == 0 {
            return Err(MeloError::Message(format!("song_not_found:{song_id}")));
        }

        let row =
            sqlx::query("SELECT id, is_favorite, rating, rated_at FROM songs WHERE id = ? LIMIT 1")
                .bind(song_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;

        Ok(SongPreferenceRecord {
            song_id: row.try_get("id").map_err(db_error)?,
            is_favorite: row.try_get::<i64, _>("is_favorite").map_err(db_error)? != 0,
            rating: u8::try_from(row.try_get::<i64, _>("rating").map_err(db_error)?).unwrap_or(0),
            rated_at: row.try_get("rated_at").map_err(db_error)?,
        })
    }

    /// 更新歌曲歌词与时间轴缓存（同步维护清洗后的纯文本列 `lyrics_plain` 以驱动 FTS5）。
    pub async fn update_song_lyrics(
        &self,
        song_id: i64,
        lyrics: Option<String>,
        lyrics_source_kind: &str,
        lyrics_source_path: Option<String>,
        lyrics_format: Option<String>,
        timed_lines_json: Option<String>,
    ) -> MeloResult<()> {
        let pool = connect(&self.settings).await?;
        let now = crate::core::db::now_text();
        let lyrics_updated_at = lyrics.as_ref().map(|_| now.clone());
        let lyrics_plain = lyrics.as_deref().map(plain_lyrics_from_raw);
        let result = sqlx::query(
            "UPDATE songs
             SET lyrics = ?, lyrics_plain = ?, lyrics_source_kind = ?, lyrics_source_path = ?,
                 lyrics_format = ?, lyrics_updated_at = ?, timed_lines_json = ?,
                 updated_at = ?
             WHERE id = ?",
        )
        .bind(lyrics)
        .bind(lyrics_plain)
        .bind(lyrics_source_kind)
        .bind(lyrics_source_path)
        .bind(lyrics_format)
        .bind(lyrics_updated_at)
        .bind(timed_lines_json)
        .bind(&now)
        .bind(song_id)
        .execute(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        if result.rows_affected() == 0 {
            return Err(MeloError::SongNotFound(song_id));
        }
        Ok(())
    }

    /// 批量读取指定歌曲集合的原始歌词与时间轴缓存（用于搜索结果构造歌词命中句段与时间戳）。
    ///
    /// # 参数
    /// - `song_ids`：目标歌曲 ID 切片
    ///
    /// # 返回值
    /// - `MeloResult<HashMap<i64, (Option<String>, Option<String>)>>`：`song_id -> (lyrics, timed_lines_json)`
    pub async fn load_lyrics_sources_for_songs(
        &self,
        song_ids: &[i64],
    ) -> MeloResult<HashMap<i64, (Option<String>, Option<String>)>> {
        if song_ids.is_empty() {
            return Ok(HashMap::new());
        }
        let pool = connect(&self.settings).await?;
        let mut out = HashMap::with_capacity(song_ids.len());
        for chunk in song_ids.chunks(200) {
            let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(
                "SELECT id, lyrics, timed_lines_json FROM songs WHERE lyrics IS NOT NULL AND id IN (",
            );
            let mut separated = qb.separated(", ");
            for &id in chunk {
                separated.push_bind(id);
            }
            separated.push_unseparated(")");
            let rows = qb.build().fetch_all(&pool).await.map_err(db_error)?;
            for row in rows {
                let id: i64 = row.try_get("id").map_err(db_error)?;
                let lyrics: Option<String> = row.try_get("lyrics").map_err(db_error)?;
                let timed: Option<String> = row.try_get("timed_lines_json").map_err(db_error)?;
                out.insert(id, (lyrics, timed));
            }
        }
        Ok(out)
    }

    /// 按 smart query 统计歌曲数量。
    pub async fn count_by_query(&self, query: &SmartQuery) -> MeloResult<usize> {
        let pool = connect(&self.settings).await?;
        Self::query_count(&mut *pool.acquire().await.map_err(db_error)?, query).await
    }

    /// 按 smart query 一次汇总歌曲数、累计总时长、最新入库时间与最多 4 个去重封面曲目 ID。
    ///
    /// # 参数
    /// - `query`：智能歌单查询条件
    ///
    /// # 返回值
    /// - `MeloResult<(usize, f64, Option<String>, Vec<i64>)>`：`(曲目数, 总时长秒, 最新 added_at, 代表封面 song_ids)`
    pub async fn summarize_by_query(
        &self,
        query: &SmartQuery,
    ) -> MeloResult<(usize, f64, Option<String>, Vec<i64>)> {
        let pool = connect(&self.settings).await?;
        let (source, params) = Self::query_source(query);
        // source 形如 " FROM songs LEFT JOIN ... WHERE ..."，将 artwork_refs JOIN 插入 WHERE 之前。
        let (from_part, where_part) = source
            .split_once(" WHERE ")
            .unwrap_or((source.as_str(), "1 = 1"));
        let sql = format!(
            "SELECT songs.id AS song_id, songs.duration_seconds, songs.added_at, songs.album_id,
                    ar.id AS artwork_id, ar.hash AS artwork_hash
             {from_part}
             LEFT JOIN artwork_refs ar ON ar.owner_kind = 'song' AND ar.owner_id = songs.id
             WHERE {where_part}
             ORDER BY songs.id ASC"
        );
        let mut q = sqlx::query(sqlx::AssertSqlSafe(sql));
        for param in params {
            q = q.bind(param);
        }
        let rows = q.fetch_all(&pool).await.map_err(db_error)?;

        let mut total_duration = 0.0f64;
        let mut latest_added: Option<String> = None;
        let mut cover_ids: Vec<i64> = Vec::new();
        let mut seen_covers: std::collections::HashSet<String> = std::collections::HashSet::new();

        for row in &rows {
            if let Some(dur) = row
                .try_get::<Option<f64>, _>("duration_seconds")
                .map_err(db_error)?
                && dur.is_finite()
                && dur > 0.0
            {
                total_duration += dur;
            }
            let added_at: String = row.try_get("added_at").map_err(db_error)?;
            if !added_at.is_empty()
                && latest_added
                    .as_deref()
                    .is_none_or(|prev| added_at.as_str() > prev)
            {
                latest_added = Some(added_at);
            }
            if cover_ids.len() < 4 {
                let artwork_id: Option<i64> = row.try_get("artwork_id").map_err(db_error)?;
                if artwork_id.is_some() {
                    let song_id: i64 = row.try_get("song_id").map_err(db_error)?;
                    let artwork_hash: Option<String> =
                        row.try_get("artwork_hash").map_err(db_error)?;
                    let album_id: Option<i64> = row.try_get("album_id").map_err(db_error)?;
                    let key = artwork_hash
                        .filter(|h| !h.trim().is_empty())
                        .unwrap_or_else(|| match album_id {
                            Some(aid) => format!("album:{aid}"),
                            None => format!("song:{song_id}"),
                        });
                    if seen_covers.insert(key) {
                        cover_ids.push(song_id);
                    }
                }
            }
        }

        Ok((rows.len(), total_duration, latest_added, cover_ids))
    }

    fn query_source(query: &SmartQuery) -> (String, Vec<String>) {
        let (filter, params) = build_song_search_sql(query);
        (
            format!(
                " FROM songs LEFT JOIN artists ON artists.id = songs.artist_id
                  LEFT JOIN albums ON albums.id = songs.album_id WHERE {filter}"
            ),
            params,
        )
    }

    async fn query_count(conn: &mut SqliteConnection, query: &SmartQuery) -> MeloResult<usize> {
        let (source, params) = Self::query_source(query);
        let mut q =
            sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(format!("SELECT COUNT(*){source}")));
        for param in params {
            q = q.bind(param);
        }
        Ok(q.fetch_one(conn).await.map_err(db_error)? as usize)
    }

    /// 分页查询摘要；总数与当前页使用同一 SQLite 读快照，不取回歌词正文。
    ///
    /// # 参数
    /// - `query`：可选智能歌单过滤条件
    /// - `limit`、`offset`：页长及起始偏移
    ///
    /// # 返回值
    /// 当前页与总匹配数。
    pub async fn list_songs_page(
        &self,
        query: Option<&SmartQuery>,
        limit: u32,
        offset: u32,
    ) -> MeloResult<(Vec<SongRecord>, usize)> {
        self.list_songs_page_sorted(query, limit, offset, TrackSortBy::Default, SortOrder::Asc)
            .await
    }

    /// 带显式多维度排序的分页查询；总数与当前页使用同一 SQLite 读快照，不取回歌词正文。
    ///
    /// # 参数
    /// - `query`：可选智能歌单过滤条件
    /// - `limit`、`offset`：页长及起始偏移
    /// - `sort_by`：排序维度
    /// - `sort_order`：排序方向
    ///
    /// # 返回值
    /// - `MeloResult<(Vec<SongRecord>, usize)>`：当前页与总匹配数
    pub async fn list_songs_page_sorted(
        &self,
        query: Option<&SmartQuery>,
        limit: u32,
        offset: u32,
        sort_by: TrackSortBy,
        sort_order: SortOrder,
    ) -> MeloResult<(Vec<SongRecord>, usize)> {
        let pool = connect(&self.settings).await?;
        let mut tx = pool.begin().await.map_err(db_error)?;
        let all = SmartQuery::default();
        let query = query.unwrap_or(&all);
        let total = Self::query_count(&mut tx, query).await?;
        let (source, params) = Self::query_source(query);
        let order_sql = build_song_order_sql(sort_by, sort_order);
        let sql = format!(
            "SELECT songs.id, songs.title, NULL AS lyrics, songs.lyrics_source_kind,
              songs.duration_seconds, artists.name AS artist, albums.title AS album,
              songs.is_favorite, songs.rating,
              songs.added_at, songs.file_mtime, songs.relative_path{source} ORDER BY {order_sql} LIMIT ? OFFSET ?"
        );
        let mut q = sqlx::query_as(sqlx::AssertSqlSafe(sql));
        for param in params {
            q = q.bind(param);
        }
        let page = q
            .bind(i64::from(limit.clamp(1, 500)))
            .bind(i64::from(offset))
            .fetch_all(&mut *tx)
            .await
            .map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok((page, total))
    }

    /// 列出所有已保存的视图排序偏好（跨浏览器/客户端同步）。
    pub async fn list_view_preferences(&self) -> MeloResult<Vec<ViewPreferenceRecord>> {
        let pool = connect(&self.settings).await?;
        let rows = sqlx::query(
            "SELECT view_key, sort_by, sort_order, updated_at
             FROM view_preferences
             ORDER BY view_key ASC",
        )
        .fetch_all(&pool)
        .await
        .map_err(db_error)?;

        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let view_key: String = row.try_get("view_key").map_err(db_error)?;
            let sort_by_raw: String = row.try_get("sort_by").map_err(db_error)?;
            let sort_order_raw: String = row.try_get("sort_order").map_err(db_error)?;
            let updated_at: String = row.try_get("updated_at").map_err(db_error)?;
            out.push(ViewPreferenceRecord {
                view_key,
                sort_by: TrackSortBy::parse_str(&sort_by_raw).unwrap_or_default(),
                sort_order: SortOrder::parse_str(&sort_order_raw).unwrap_or(SortOrder::Desc),
                updated_at,
            });
        }
        Ok(out)
    }

    /// 保存或更新指定视图的排序偏好（纯 SQLite 持久化，不受 `library.read_only` 限制）。
    ///
    /// # 参数
    /// - `view_key`：视图标识（如 `library`、`favorites`、`folders`、`playlist:VocaloidCN`）
    /// - `sort_by`：排序维度
    /// - `sort_order`：排序方向
    ///
    /// # 返回值
    /// - `MeloResult<ViewPreferenceRecord>`：保存后的偏好记录
    pub async fn upsert_view_preference(
        &self,
        view_key: &str,
        sort_by: TrackSortBy,
        sort_order: SortOrder,
    ) -> MeloResult<ViewPreferenceRecord> {
        let pool = connect(&self.settings).await?;
        let now = crate::core::db::now_text();
        sqlx::query(
            "INSERT INTO view_preferences (view_key, sort_by, sort_order, updated_at)
             VALUES (?, ?, ?, ?)
             ON CONFLICT(view_key) DO UPDATE SET
                 sort_by = excluded.sort_by,
                 sort_order = excluded.sort_order,
                 updated_at = excluded.updated_at",
        )
        .bind(view_key)
        .bind(sort_by.as_str())
        .bind(sort_order.as_str())
        .bind(&now)
        .execute(&pool)
        .await
        .map_err(db_error)?;

        Ok(ViewPreferenceRecord {
            view_key: view_key.to_string(),
            sort_by,
            sort_order,
            updated_at: now,
        })
    }

    /// 列出智能歌单的歌曲，不限页长。
    pub async fn list_by_query(&self, query: &SmartQuery) -> MeloResult<Vec<SongRecord>> {
        let pool = connect(&self.settings).await?;
        let (source, params) = Self::query_source(query);
        let sql = format!(
            "SELECT songs.id, songs.title, songs.lyrics, songs.lyrics_source_kind,
              songs.duration_seconds, artists.name AS artist, albums.title AS album,
              songs.is_favorite, songs.rating,
              songs.added_at, songs.file_mtime, songs.relative_path{source} ORDER BY songs.id"
        );
        let mut q = sqlx::query_as(sqlx::AssertSqlSafe(sql));
        for param in params {
            q = q.bind(param);
        }
        q.fetch_all(&pool).await.map_err(db_error)
    }

    /// 直接取智能歌单的队列字段，避免按歌曲逐项回查。
    pub(crate) async fn queue_for_query(&self, query: &SmartQuery) -> MeloResult<Vec<QueueItem>> {
        let pool = connect(&self.settings).await?;
        let (source, params) = Self::query_source(query);
        let sql = format!(
            "SELECT songs.id, songs.path, songs.title, songs.duration_seconds{source} ORDER BY songs.id"
        );
        let mut q =
            sqlx::query_as::<_, (i64, String, String, Option<f64>)>(sqlx::AssertSqlSafe(sql));
        for param in params {
            q = q.bind(param);
        }
        Ok(q.fetch_all(&pool)
            .await
            .map_err(db_error)?
            .into_iter()
            .map(|(song_id, path, title, duration_seconds)| QueueItem {
                song_id,
                path,
                title,
                duration_seconds,
            })
            .collect())
    }

    /// 利用 SQLite FTS5 进行快速全文检索（供 v2 高性能搜索入口调用）。
    ///
    /// # 参数
    /// - `term`：全文检索词
    /// - `limit`：返回条数上限
    ///
    /// # 返回值
    /// - `MeloResult<Vec<SongRecord>>`：命中的歌曲摘要列表
    pub async fn search_fts(&self, term: &str, limit: usize) -> MeloResult<Vec<SongRecord>> {
        let term = term.trim();
        if term.is_empty() {
            return Ok(Vec::new());
        }
        let pool = connect(&self.settings).await?;
        if term.chars().count() < 3 {
            let pattern = format!("%{term}%");
            return sqlx::query_as(
                "SELECT s.id, s.title, s.lyrics, s.lyrics_source_kind,
                s.duration_seconds, a.name AS artist, al.title AS album,
                s.is_favorite, s.rating, s.added_at, s.file_mtime, s.relative_path
                FROM songs s
                LEFT JOIN artists a ON s.artist_id=a.id
                LEFT JOIN albums al ON s.album_id=al.id
                WHERE s.title LIKE ? OR s.lyrics LIKE ? OR s.genre LIKE ? ORDER BY s.id LIMIT ?",
            )
            .bind(&pattern)
            .bind(&pattern)
            .bind(&pattern)
            .bind(limit.clamp(1, 500) as i64)
            .fetch_all(&pool)
            .await
            .map_err(db_error);
        }
        // 用双引号转义 FTS5 特殊字符，避免用户输入连字符/冒号触发语法错误。
        let escaped = format!("\"{}\"", term.replace('"', "\"\""));
        let rows = sqlx::query(
            "SELECT s.id, s.title, s.lyrics, s.lyrics_source_kind,
                    s.duration_seconds, a.name AS artist, al.title AS album,
                    s.is_favorite, s.rating,
                    s.added_at, s.file_mtime, s.relative_path
             FROM songs_fts f
             JOIN songs s ON s.id = f.rowid
             LEFT JOIN artists a ON a.id = s.artist_id
             LEFT JOIN albums al ON al.id = s.album_id
             WHERE songs_fts MATCH ?
             ORDER BY bm25(songs_fts), s.id ASC
             LIMIT ?",
        )
        .bind(escaped)
        .bind(limit.clamp(1, 500) as i64)
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        rows.into_iter()
            .map(|row| {
                Ok(SongRecord {
                    id: row.try_get("id")?,
                    title: row.try_get("title")?,
                    artist: row.try_get("artist")?,
                    album: row.try_get("album")?,
                    duration_seconds: row.try_get("duration_seconds")?,
                    lyrics: row.try_get("lyrics")?,
                    lyrics_source_kind: row.try_get("lyrics_source_kind")?,
                    is_favorite: row.try_get::<i64, _>("is_favorite")? != 0,
                    rating: u8::try_from(row.try_get::<i64, _>("rating")?).unwrap_or(0),
                    added_at: row.try_get("added_at")?,
                    file_mtime: row.try_get("file_mtime")?,
                    relative_path: row.try_get("relative_path")?,
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()
            .map_err(|err| MeloError::Message(err.to_string()))
    }

    /// 按歌曲 ID 列表分批从数据库删除失效歌曲记录（外键级联清理封面/歌单/播放历史并触发 FTS5 同步）。
    ///
    /// # 参数
    /// - `song_ids`：待清理的歌曲 ID 列表
    ///
    /// # 返回值
    /// - `MeloResult<u64>`：实际删除的歌曲行数
    pub async fn delete_songs_by_ids(&self, song_ids: &[i64]) -> MeloResult<u64> {
        if song_ids.is_empty() {
            return Ok(0);
        }
        let pool = connect(&self.settings).await?;
        let mut tx = pool
            .begin()
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let mut total_deleted = 0u64;

        for chunk in song_ids.chunks(400) {
            let placeholders = vec!["?"; chunk.len()].join(", ");
            let sql = format!("DELETE FROM songs WHERE id IN ({placeholders})");
            let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
            for id in chunk {
                query = query.bind(*id);
            }
            let result = query
                .execute(&mut *tx)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
            total_deleted = total_deleted.saturating_add(result.rows_affected());
        }

        // 顺手清理不再被任何歌曲引用的孤立专辑与艺术家。
        sqlx::query("DELETE FROM albums WHERE id NOT IN (SELECT DISTINCT album_id FROM songs WHERE album_id IS NOT NULL)")
            .execute(&mut *tx)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        sqlx::query(
            "DELETE FROM artists
             WHERE id NOT IN (SELECT DISTINCT artist_id FROM songs WHERE artist_id IS NOT NULL)
               AND id NOT IN (SELECT DISTINCT album_artist_id FROM albums WHERE album_artist_id IS NOT NULL)",
        )
        .execute(&mut *tx)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        tx.commit()
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(total_deleted)
    }
}

#[async_trait]
impl LibraryStore for LibraryRepository {
    async fn upsert_song(
        &self,
        path: &Path,
        metadata: &SongMetadata,
        lyrics_source_path: Option<&str>,
        cover_path: Option<&Path>,
    ) -> MeloResult<i64> {
        Self::upsert_song(self, path, metadata, lyrics_source_path, cover_path).await
    }

    async fn list_songs(&self) -> MeloResult<Vec<SongRecord>> {
        Self::list_songs(self).await
    }

    async fn song_ids_by_paths(&self, paths: &[PathBuf]) -> MeloResult<Vec<i64>> {
        Self::song_ids_by_paths(self, paths).await
    }

    async fn queue_items_by_song_ids(&self, song_ids: &[i64]) -> MeloResult<Vec<QueueItem>> {
        Self::queue_items_by_song_ids(self, song_ids).await
    }

    async fn track_content(&self, song_id: i64) -> MeloResult<Option<TrackContentRecord>> {
        Self::track_content(self, song_id).await
    }

    async fn list_by_query(&self, query: &SmartQuery) -> MeloResult<Vec<SongRecord>> {
        Self::list_by_query(self, query).await
    }

    async fn list_artists(&self) -> MeloResult<Vec<ArtistSummaryRecord>> {
        Self::list_artists(self).await
    }

    async fn list_albums(&self) -> MeloResult<Vec<AlbumSummaryRecord>> {
        Self::list_albums(self).await
    }

    async fn library_stats(&self) -> MeloResult<LibraryStatsRecord> {
        Self::library_stats(self).await
    }

    async fn artwork_ref(
        &self,
        owner_kind: &str,
        owner_id: i64,
    ) -> MeloResult<Option<ArtworkRefRecord>> {
        Self::artwork_ref(self, owner_kind, owner_id).await
    }
}

#[cfg(test)]
mod tests;
