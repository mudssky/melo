use std::collections::HashMap;
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use sqlx::{Row, SqlitePool};

use crate::core::config::settings::{LibraryRootConfig, Settings};
use crate::core::db::connection::connect;
use crate::core::db::traits::LibraryStore;
use crate::core::error::{MeloError, MeloResult};
use crate::core::model::player::QueueItem;
use crate::domain::library::cover_cache::CoverCache;
use crate::domain::library::lyrics::{parse_lyrics_timeline, timed_lines_to_json};
use crate::domain::library::metadata::SongMetadata;
use crate::domain::playlist::query::SmartQuery;

/// 扫描后返回给调用方的歌曲摘要。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, utoipa::ToSchema)]
pub struct SongRecord {
    /// 歌曲 ID。
    pub id: i64,
    /// 标题。
    pub title: String,
    /// 艺术家名（可能为空）。
    pub artist: Option<String>,
    /// 时长（秒）。
    pub duration_seconds: Option<f64>,
    /// 歌词文本。
    pub lyrics: Option<String>,
    /// 歌词来源类型。
    pub lyrics_source_kind: String,
}

/// 艺术家摘要记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtistSummaryRecord {
    /// 艺术家 ID。
    pub id: i64,
    /// 艺术家名称。
    pub name: String,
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
}

/// 构造曲目内容快照时所需的歌曲详情记录。
#[derive(Debug, Clone)]
pub struct TrackContentRecord {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 文件路径。
    pub path: String,
    /// 标题。
    pub title: String,
    /// 艺术家名。
    pub artist: Option<String>,
    /// 专辑名。
    pub album: Option<String>,
    /// 时长秒数。
    pub duration_seconds: Option<f64>,
    /// 原始歌词文本。
    pub lyrics: Option<String>,
    /// 歌词来源类型。
    pub lyrics_source_kind: String,
    /// 歌词格式。
    pub lyrics_format: Option<String>,
    /// 时间轴 JSON 缓存。
    pub timed_lines_json: Option<String>,
    /// 文件修改时间戳。
    pub file_mtime: i64,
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

/// 单首歌曲的文件指纹（用于增量扫描快速跳过未变更文件）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SongFingerprint {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 数据库记录的文件字节大小。
    pub file_size: i64,
    /// 数据库记录的文件修改时间戳（秒）。
    pub file_mtime: i64,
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

    /// 确保艺术家记录存在并返回 ID。
    async fn ensure_artist(
        pool: &SqlitePool,
        artist_name: Option<&str>,
    ) -> MeloResult<Option<i64>> {
        let Some(artist_name) = artist_name.filter(|name| !name.is_empty()) else {
            return Ok(None);
        };

        if let Some(id) =
            sqlx::query_scalar::<_, i64>("SELECT id FROM artists WHERE name = ? LIMIT 1")
                .bind(artist_name)
                .fetch_optional(pool)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?
        {
            return Ok(Some(id));
        }

        let now = crate::core::db::now_text();
        let inserted = sqlx::query(
            "INSERT INTO artists (name, sort_name, search_name, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(artist_name)
        .bind(artist_name)
        .bind(artist_name.to_lowercase())
        .bind(&now)
        .bind(&now)
        .execute(pool)
        .await;

        match inserted {
            Ok(result) => Ok(Some(result.last_insert_rowid())),
            Err(_) => {
                // 并发扫描下若命中 UNIQUE 冲突，回查既有记录保证幂等。
                let id =
                    sqlx::query_scalar::<_, i64>("SELECT id FROM artists WHERE name = ? LIMIT 1")
                        .bind(artist_name)
                        .fetch_one(pool)
                        .await
                        .map_err(|err| MeloError::Message(err.to_string()))?;
                Ok(Some(id))
            }
        }
    }

    /// 确保专辑记录存在并返回 ID。
    async fn ensure_album(
        pool: &SqlitePool,
        album_title: Option<&str>,
        artist_id: Option<i64>,
    ) -> MeloResult<Option<i64>> {
        let Some(album_title) = album_title.filter(|title| !title.is_empty()) else {
            return Ok(None);
        };

        if let Some(id) =
            sqlx::query_scalar::<_, i64>("SELECT id FROM albums WHERE title = ? LIMIT 1")
                .bind(album_title)
                .fetch_optional(pool)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?
        {
            return Ok(Some(id));
        }

        let now = crate::core::db::now_text();
        let result = sqlx::query(
            "INSERT INTO albums (title, album_artist_id, year, source_dir, created_at, updated_at)
             VALUES (?, ?, NULL, NULL, ?, ?)",
        )
        .bind(album_title)
        .bind(artist_id)
        .bind(&now)
        .bind(&now)
        .execute(pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(Some(result.last_insert_rowid()))
    }

    /// 读取文件大小和修改时间。
    fn file_stats(path: &Path) -> MeloResult<(i64, i64)> {
        let metadata =
            std::fs::metadata(path).map_err(|err| MeloError::Message(err.to_string()))?;
        let file_size =
            i64::try_from(metadata.len()).map_err(|err| MeloError::Message(err.to_string()))?;
        let file_mtime = metadata
            .modified()
            .ok()
            .and_then(|mtime| mtime.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|duration| duration.as_secs() as i64)
            .unwrap_or_default();
        Ok((file_size, file_mtime))
    }

    /// 按需替换歌曲封面引用，并写入内容寻址缓存。
    async fn replace_artwork_ref(
        pool: &SqlitePool,
        settings: &Settings,
        song_id: i64,
        metadata: &SongMetadata,
        cover_path: Option<&Path>,
    ) -> MeloResult<()> {
        sqlx::query("DELETE FROM artwork_refs WHERE owner_kind = 'song' AND owner_id = ?")
            .bind(song_id)
            .execute(pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        let now = crate::core::db::now_text();
        let cache = CoverCache::from_settings(settings);

        if let Some(cover_path) = cover_path {
            let bytes =
                std::fs::read(cover_path).map_err(|err| MeloError::Message(err.to_string()))?;
            let mime_hint = mime_guess::from_path(cover_path)
                .first_raw()
                .map(|value| value.to_string());
            let stored = cache.store_bytes(&bytes, mime_hint.as_deref())?;
            sqlx::query(
                "INSERT INTO artwork_refs
                 (owner_kind, owner_id, source_kind, source_path, embedded_song_id, mime, cache_path, hash, updated_at)
                 VALUES ('song', ?, 'sidecar', ?, NULL, ?, ?, ?, ?)",
            )
            .bind(song_id)
            .bind(cover_path.to_string_lossy().into_owned())
            .bind(stored.mime)
            .bind(stored.relative_path)
            .bind(stored.hash)
            .bind(&now)
            .execute(pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        } else if let Some(embedded_artwork) = &metadata.embedded_artwork {
            let stored =
                cache.store_bytes(&embedded_artwork.bytes, embedded_artwork.mime.as_deref())?;
            sqlx::query(
                "INSERT INTO artwork_refs
                 (owner_kind, owner_id, source_kind, source_path, embedded_song_id, mime, cache_path, hash, updated_at)
                 VALUES ('song', ?, 'embedded', NULL, ?, ?, ?, ?, ?)",
            )
            .bind(song_id)
            .bind(song_id)
            .bind(stored.mime)
            .bind(stored.relative_path)
            .bind(stored.hash)
            .bind(&now)
            .execute(pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        }

        Ok(())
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
        let artist_id = Self::ensure_artist(pool, metadata.artist.as_deref()).await?;
        let album_id = Self::ensure_album(pool, metadata.album.as_deref(), artist_id).await?;
        let (file_size, file_mtime) = Self::file_stats(path)?;
        let path_text = path.to_string_lossy().into_owned();
        let now = crate::core::db::now_text();
        let lyrics_updated_at = metadata.lyrics.as_ref().map(|_| now.clone());
        let timed_lines_json = metadata.lyrics.as_ref().and_then(|raw| {
            let lines = parse_lyrics_timeline(raw);
            if lines.is_empty() {
                None
            } else {
                timed_lines_to_json(&lines).ok()
            }
        });

        let existing_id =
            sqlx::query_scalar::<_, i64>("SELECT id FROM songs WHERE path = ? LIMIT 1")
                .bind(&path_text)
                .fetch_optional(pool)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;

        let song_id = if let Some(song_id) = existing_id {
            sqlx::query(
                "UPDATE songs SET
                    title = ?, artist_id = ?, album_id = ?,
                    track_no = ?, disc_no = ?, duration_seconds = ?, genre = ?,
                    lyrics = ?, lyrics_source_kind = ?, lyrics_source_path = ?,
                    lyrics_format = ?, lyrics_updated_at = ?, timed_lines_json = ?,
                    format = ?, bitrate = ?, sample_rate = ?, bit_depth = ?, channels = ?,
                    file_size = ?, file_mtime = ?, scanned_at = ?, updated_at = ?
                 WHERE id = ?",
            )
            .bind(&metadata.title)
            .bind(artist_id)
            .bind(album_id)
            .bind(metadata.track_no.map(i64::from))
            .bind(metadata.disc_no.map(i64::from))
            .bind(metadata.duration_seconds)
            .bind(&metadata.genre)
            .bind(&metadata.lyrics)
            .bind(metadata.lyrics_source_kind.as_str())
            .bind(lyrics_source_path)
            .bind(&metadata.lyrics_format)
            .bind(&lyrics_updated_at)
            .bind(&timed_lines_json)
            .bind(&metadata.format)
            .bind(metadata.bitrate.map(i64::from))
            .bind(metadata.sample_rate.map(i64::from))
            .bind(metadata.bit_depth.map(i64::from))
            .bind(metadata.channels.map(i64::from))
            .bind(file_size)
            .bind(file_mtime)
            .bind(&now)
            .bind(&now)
            .bind(song_id)
            .execute(pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
            song_id
        } else {
            let result = sqlx::query(
                "INSERT INTO songs (
                    path, title, artist_id, album_id,
                    track_no, disc_no, duration_seconds, genre,
                    lyrics, lyrics_source_kind, lyrics_source_path,
                    lyrics_format, lyrics_updated_at, timed_lines_json,
                    format, bitrate, sample_rate, bit_depth, channels,
                    file_size, file_mtime, added_at, scanned_at, updated_at
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(&path_text)
            .bind(&metadata.title)
            .bind(artist_id)
            .bind(album_id)
            .bind(metadata.track_no.map(i64::from))
            .bind(metadata.disc_no.map(i64::from))
            .bind(metadata.duration_seconds)
            .bind(&metadata.genre)
            .bind(&metadata.lyrics)
            .bind(metadata.lyrics_source_kind.as_str())
            .bind(lyrics_source_path)
            .bind(&metadata.lyrics_format)
            .bind(&lyrics_updated_at)
            .bind(&timed_lines_json)
            .bind(&metadata.format)
            .bind(metadata.bitrate.map(i64::from))
            .bind(metadata.sample_rate.map(i64::from))
            .bind(metadata.bit_depth.map(i64::from))
            .bind(metadata.channels.map(i64::from))
            .bind(file_size)
            .bind(file_mtime)
            .bind(&now)
            .bind(&now)
            .bind(&now)
            .execute(pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
            result.last_insert_rowid()
        };

        if cover_path.is_some() || metadata.embedded_artwork.is_some() {
            Self::replace_artwork_ref(pool, &self.settings, song_id, metadata, cover_path).await?;
        }

        Ok(song_id)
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
                    songs.duration_seconds, artists.name AS artist
             FROM songs
             LEFT JOIN artists ON artists.id = songs.artist_id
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
                    duration_seconds: row.try_get("duration_seconds")?,
                    lyrics: row.try_get("lyrics")?,
                    lyrics_source_kind: row.try_get("lyrics_source_kind")?,
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()
            .map_err(|err| MeloError::Message(err.to_string()))
    }

    /// 列出全部艺术家摘要。
    pub async fn list_artists(&self) -> MeloResult<Vec<ArtistSummaryRecord>> {
        let pool = connect(&self.settings).await?;
        let rows = sqlx::query("SELECT id, name FROM artists ORDER BY name ASC")
            .fetch_all(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        rows.into_iter()
            .map(|row| {
                Ok(ArtistSummaryRecord {
                    id: row.try_get("id")?,
                    name: row.try_get("name")?,
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()
            .map_err(|err| MeloError::Message(err.to_string()))
    }

    /// 列出全部专辑摘要。
    pub async fn list_albums(&self) -> MeloResult<Vec<AlbumSummaryRecord>> {
        let pool = connect(&self.settings).await?;
        let rows = sqlx::query("SELECT id, title, year FROM albums ORDER BY title ASC")
            .fetch_all(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        rows.into_iter()
            .map(|row| {
                Ok(AlbumSummaryRecord {
                    id: row.try_get("id")?,
                    title: row.try_get("title")?,
                    year: row.try_get("year")?,
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()
            .map_err(|err| MeloError::Message(err.to_string()))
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

        Ok(LibraryStatsRecord {
            songs,
            artists,
            albums,
        })
    }

    /// 按归属类型与 ID 查询封面引用。
    pub async fn artwork_ref(
        &self,
        owner_kind: &str,
        owner_id: i64,
    ) -> MeloResult<Option<ArtworkRefRecord>> {
        let pool = connect(&self.settings).await?;
        let row = sqlx::query(
            "SELECT source_kind, source_path, cache_path, hash, mime
             FROM artwork_refs
             WHERE owner_kind = ? AND owner_id = ?
             LIMIT 1",
        )
        .bind(owner_kind)
        .bind(owner_id)
        .fetch_optional(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        row.map(|row| {
            Ok(ArtworkRefRecord {
                source_kind: row.try_get("source_kind")?,
                source_path: row.try_get("source_path")?,
                cache_path: row.try_get("cache_path")?,
                hash: row.try_get("hash")?,
                mime: row.try_get("mime")?,
            })
        })
        .transpose()
        .map_err(|err: sqlx::Error| MeloError::Message(err.to_string()))
    }

    /// 按文件路径顺序返回对应歌曲 ID。
    pub async fn song_ids_by_paths(&self, paths: &[PathBuf]) -> MeloResult<Vec<i64>> {
        let pool = connect(&self.settings).await?;
        let mut song_ids = Vec::with_capacity(paths.len());

        for path in paths {
            let path_text = path.to_string_lossy().into_owned();
            let song_id =
                sqlx::query_scalar::<_, i64>("SELECT id FROM songs WHERE path = ? LIMIT 1")
                    .bind(&path_text)
                    .fetch_optional(&pool)
                    .await
                    .map_err(|err| MeloError::Message(err.to_string()))?
                    .ok_or_else(|| MeloError::Message(format!("未找到歌曲: {path_text}")))?;
            song_ids.push(song_id);
        }

        Ok(song_ids)
    }

    /// 按歌曲 ID 顺序构造播放器队列项。
    pub async fn queue_items_by_song_ids(&self, song_ids: &[i64]) -> MeloResult<Vec<QueueItem>> {
        let pool = connect(&self.settings).await?;
        let mut items = Vec::with_capacity(song_ids.len());

        for song_id in song_ids {
            let row = sqlx::query(
                "SELECT id, path, title, duration_seconds FROM songs WHERE id = ? LIMIT 1",
            )
            .bind(*song_id)
            .fetch_optional(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?
            .ok_or_else(|| MeloError::Message(format!("未找到歌曲: {song_id}")))?;
            items.push(QueueItem {
                song_id: row
                    .try_get("id")
                    .map_err(|err| MeloError::Message(err.to_string()))?,
                path: row
                    .try_get("path")
                    .map_err(|err| MeloError::Message(err.to_string()))?,
                title: row
                    .try_get("title")
                    .map_err(|err| MeloError::Message(err.to_string()))?,
                duration_seconds: row
                    .try_get("duration_seconds")
                    .map_err(|err| MeloError::Message(err.to_string()))?,
            });
        }

        Ok(items)
    }

    /// 按歌曲 ID 查询封面引用。
    pub async fn artwork_for_song(&self, song_id: i64) -> MeloResult<Option<ArtworkRefRecord>> {
        self.artwork_ref("song", song_id).await
    }

    /// 解析歌曲封面字节（完整图或缩略图）。
    pub async fn artwork_bytes_for_song(
        &self,
        song_id: i64,
        size: &str,
    ) -> MeloResult<Option<crate::domain::library::cover_cache::CoverBytes>> {
        let Some(record) = self.artwork_for_song(song_id).await? else {
            return Ok(None);
        };
        let cache = CoverCache::from_settings(&self.settings);
        let size = size.trim().to_ascii_lowercase();

        if let Some(cache_path) = record.cache_path.as_deref() {
            let abs = cache.absolute_path(cache_path);
            if abs.exists() {
                if size == "thumb" {
                    let hash = record.hash.clone().unwrap_or_else(|| {
                        Path::new(cache_path)
                            .file_stem()
                            .and_then(|stem| stem.to_str())
                            .unwrap_or("unknown")
                            .to_string()
                    });
                    return Ok(Some(cache.read_or_create_thumb(&hash, cache_path)?));
                }
                return Ok(Some(cache.read_full(cache_path, record.mime.as_deref())?));
            }
        }

        if let Some(source_path) = record.source_path.as_deref() {
            let bytes =
                std::fs::read(source_path).map_err(|err| MeloError::Message(err.to_string()))?;
            let stored = cache.store_bytes(&bytes, record.mime.as_deref())?;
            let _ = self
                .backfill_artwork_cache(song_id, &stored.relative_path, &stored.hash, &stored.mime)
                .await;
            if size == "thumb" {
                return Ok(Some(
                    cache.read_or_create_thumb(&stored.hash, &stored.relative_path)?,
                ));
            }
            return Ok(Some(crate::domain::library::cover_cache::CoverBytes {
                bytes,
                mime: stored.mime,
                hash: Some(stored.hash),
            }));
        }

        Ok(None)
    }

    /// 回填封面缓存字段。
    async fn backfill_artwork_cache(
        &self,
        song_id: i64,
        cache_path: &str,
        hash: &str,
        mime: &str,
    ) -> MeloResult<()> {
        let pool = connect(&self.settings).await?;
        sqlx::query(
            "UPDATE artwork_refs
             SET cache_path = ?, hash = ?, mime = ?, updated_at = ?
             WHERE owner_kind = 'song' AND owner_id = ?",
        )
        .bind(cache_path)
        .bind(hash)
        .bind(mime)
        .bind(crate::core::db::now_text())
        .bind(song_id)
        .execute(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(())
    }

    /// 列出库中仍被引用的封面 hash。
    pub async fn list_artwork_hashes(&self) -> MeloResult<Vec<String>> {
        let pool = connect(&self.settings).await?;
        sqlx::query_scalar::<_, String>("SELECT hash FROM artwork_refs WHERE hash IS NOT NULL")
            .fetch_all(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))
    }

    /// 按歌曲 ID 读取曲目内容快照所需的歌曲详情（单次 JOIN）。
    pub async fn track_content(&self, song_id: i64) -> MeloResult<Option<TrackContentRecord>> {
        let pool = connect(&self.settings).await?;
        let row = sqlx::query(
            "SELECT s.id, s.path, s.title, a.name AS artist, al.title AS album,
                    s.duration_seconds, s.lyrics, s.lyrics_source_kind, s.lyrics_format,
                    s.timed_lines_json, s.file_mtime, s.updated_at
             FROM songs s
             LEFT JOIN artists a ON a.id = s.artist_id
             LEFT JOIN albums al ON al.id = s.album_id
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
                path: row.try_get("path")?,
                title: row.try_get("title")?,
                artist: row.try_get("artist")?,
                album: row.try_get("album")?,
                duration_seconds: row.try_get("duration_seconds")?,
                lyrics: row.try_get("lyrics")?,
                lyrics_source_kind: row.try_get("lyrics_source_kind")?,
                lyrics_format: row.try_get("lyrics_format")?,
                timed_lines_json: row.try_get("timed_lines_json")?,
                file_mtime: row.try_get("file_mtime")?,
                updated_at: row.try_get("updated_at")?,
            })
        })
        .transpose()
        .map_err(|err: sqlx::Error| MeloError::Message(err.to_string()))
    }

    /// 更新歌曲歌词与时间轴缓存。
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
        let result = sqlx::query(
            "UPDATE songs
             SET lyrics = ?, lyrics_source_kind = ?, lyrics_source_path = ?,
                 lyrics_format = ?, lyrics_updated_at = ?, timed_lines_json = ?,
                 updated_at = ?
             WHERE id = ?",
        )
        .bind(lyrics)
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
            return Err(MeloError::Message(format!("song_not_found:{song_id}")));
        }
        Ok(())
    }

    /// 按 smart query 统计歌曲数量。
    pub async fn count_by_query(&self, query: &SmartQuery) -> MeloResult<usize> {
        Ok(self.list_by_query(query).await?.len())
    }

    /// 按 smart query 列出歌曲。
    pub async fn list_by_query(&self, query: &SmartQuery) -> MeloResult<Vec<SongRecord>> {
        let pool = connect(&self.settings).await?;
        let (where_sql, params) = crate::domain::library::query::build_song_search_sql(query);
        let sql = format!(
            "SELECT songs.id, songs.title, songs.lyrics, songs.lyrics_source_kind,
                    songs.duration_seconds, artists.name AS artist
             FROM songs
             LEFT JOIN artists ON artists.id = songs.artist_id
             LEFT JOIN albums ON albums.id = songs.album_id
             WHERE {where_sql}
             ORDER BY songs.id ASC"
        );

        // `where_sql` 仅由内部白名单字段名与 `?` 参数占位符构造，所有用户值均经 `.bind()` 绑定。
        let mut q = sqlx::query(sqlx::AssertSqlSafe(sql));
        for param in params {
            q = q.bind(param);
        }
        let rows = q
            .fetch_all(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        rows.into_iter()
            .map(|row| {
                Ok(SongRecord {
                    id: row.try_get("id")?,
                    title: row.try_get("title")?,
                    artist: row.try_get("artist")?,
                    duration_seconds: row.try_get("duration_seconds")?,
                    lyrics: row.try_get("lyrics")?,
                    lyrics_source_kind: row.try_get("lyrics_source_kind")?,
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()
            .map_err(|err| MeloError::Message(err.to_string()))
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
        // 用双引号转义 FTS5 特殊字符，避免用户输入连字符/冒号触发语法错误。
        let escaped = format!("\"{}\"", term.replace('"', "\"\""));
        let rows = sqlx::query(
            "SELECT s.id, s.title, s.lyrics, s.lyrics_source_kind,
                    s.duration_seconds, a.name AS artist
             FROM songs_fts f
             JOIN songs s ON s.id = f.rowid
             LEFT JOIN artists a ON a.id = s.artist_id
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
                    duration_seconds: row.try_get("duration_seconds")?,
                    lyrics: row.try_get("lyrics")?,
                    lyrics_source_kind: row.try_get("lyrics_source_kind")?,
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()
            .map_err(|err| MeloError::Message(err.to_string()))
    }

    /// 规范化曲库根目录路径字符串（去除尾部斜杠，保留 POSIX 根 `/`）。
    ///
    /// # 参数
    /// - `raw`：原始目录路径
    ///
    /// # 返回值
    /// - `String`：规范化路径
    pub fn normalize_root_path(raw: &str) -> String {
        let trimmed = raw.trim();
        if trimmed == "/" {
            return "/".to_string();
        }
        let stripped = trimmed.trim_end_matches(['/', '\\']);
        if stripped.is_empty() {
            trimmed.to_string()
        } else {
            stripped.to_string()
        }
    }

    /// 构造用于精确匹配某根目录及其子路径的 SQL LIKE 模式（转义 `%`、`_`、`\`）。
    fn root_like_patterns(normalized_root: &str) -> (String, String) {
        let escaped = normalized_root
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        if normalized_root == "/" {
            ("/%".to_string(), "/%".to_string())
        } else {
            (format!("{escaped}/%"), format!("{escaped}\\\\%"))
        }
    }

    /// 判断给定文件路径是否落在指定规范化根目录之下。
    fn path_is_under_root(path: &str, normalized_root: &str) -> bool {
        if path == normalized_root {
            return true;
        }
        if normalized_root == "/" {
            return path.starts_with('/');
        }
        path.starts_with(&format!("{normalized_root}/"))
            || path.starts_with(&format!("{normalized_root}\\"))
    }

    /// 统计单个规范化根目录下的歌曲数量。
    async fn count_songs_under_root_with_pool(
        pool: &SqlitePool,
        normalized_root: &str,
    ) -> MeloResult<u64> {
        let (slash_pat, backslash_pat) = Self::root_like_patterns(normalized_root);
        let count = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM songs
             WHERE path = ?
                OR path LIKE ? ESCAPE '\\'
                OR path LIKE ? ESCAPE '\\'",
        )
        .bind(normalized_root)
        .bind(slash_pat)
        .bind(backslash_pat)
        .fetch_one(pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(u64::try_from(count).unwrap_or(0))
    }

    /// 将单行 `library_roots` 转换为领域记录。
    async fn hydrate_library_root(
        pool: &SqlitePool,
        row: sqlx::sqlite::SqliteRow,
    ) -> MeloResult<LibraryRootRecord> {
        let path: String = row
            .try_get("path")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let song_count = Self::count_songs_under_root_with_pool(pool, &path).await?;
        let read_only: i64 = row
            .try_get("read_only")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let enabled: i64 = row
            .try_get("enabled")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let from_config: i64 = row
            .try_get("from_config")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let last_scan_added: i64 = row
            .try_get("last_scan_added")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let last_scan_updated: i64 = row
            .try_get("last_scan_updated")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let last_scan_skipped: i64 = row
            .try_get("last_scan_skipped")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let last_scan_pruned: i64 = row
            .try_get("last_scan_pruned")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let last_scan_errors: i64 = row
            .try_get("last_scan_errors")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(LibraryRootRecord {
            id: row
                .try_get("id")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            path,
            name: row
                .try_get("name")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            read_only: read_only != 0,
            enabled: enabled != 0,
            from_config: from_config != 0,
            song_count,
            last_scanned_at: row
                .try_get("last_scanned_at")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            last_scan_duration_ms: row
                .try_get("last_scan_duration_ms")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            last_scan_added: u64::try_from(last_scan_added).unwrap_or(0),
            last_scan_updated: u64::try_from(last_scan_updated).unwrap_or(0),
            last_scan_skipped: u64::try_from(last_scan_skipped).unwrap_or(0),
            last_scan_pruned: u64::try_from(last_scan_pruned).unwrap_or(0),
            last_scan_errors: u64::try_from(last_scan_errors).unwrap_or(0),
            last_scan_error_summary: row
                .try_get("last_scan_error_summary")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            created_at: row
                .try_get("created_at")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            updated_at: row
                .try_get("updated_at")
                .map_err(|err| MeloError::Message(err.to_string()))?,
        })
    }

    /// 列出全部已注册的曲库根目录。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<Vec<LibraryRootRecord>>`：根目录列表（含曲目数与最近扫描统计）
    pub async fn list_library_roots(&self) -> MeloResult<Vec<LibraryRootRecord>> {
        let pool = connect(&self.settings).await?;
        let rows = sqlx::query(
            "SELECT id, path, name, read_only, enabled, from_config,
                    last_scanned_at, last_scan_duration_ms,
                    last_scan_added, last_scan_updated, last_scan_skipped,
                    last_scan_pruned, last_scan_errors, last_scan_error_summary,
                    created_at, updated_at
             FROM library_roots
             ORDER BY id ASC",
        )
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        let mut items = Vec::with_capacity(rows.len());
        for row in rows {
            items.push(Self::hydrate_library_root(&pool, row).await?);
        }
        Ok(items)
    }

    /// 按 ID 获取单个曲库根目录。
    ///
    /// # 参数
    /// - `id`：根目录 ID
    ///
    /// # 返回值
    /// - `MeloResult<Option<LibraryRootRecord>>`：命中记录或 `None`
    pub async fn get_library_root(&self, id: i64) -> MeloResult<Option<LibraryRootRecord>> {
        let pool = connect(&self.settings).await?;
        let row = sqlx::query(
            "SELECT id, path, name, read_only, enabled, from_config,
                    last_scanned_at, last_scan_duration_ms,
                    last_scan_added, last_scan_updated, last_scan_skipped,
                    last_scan_pruned, last_scan_errors, last_scan_error_summary,
                    created_at, updated_at
             FROM library_roots
             WHERE id = ?
             LIMIT 1",
        )
        .bind(id)
        .fetch_optional(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        match row {
            Some(row) => Ok(Some(Self::hydrate_library_root(&pool, row).await?)),
            None => Ok(None),
        }
    }

    /// 新增或更新曲库根目录（按规范化路径幂等去重）。
    ///
    /// # 参数
    /// - `path`：目录路径
    /// - `name`：可选展示名称
    /// - `read_only`：是否启用只读保护
    /// - `enabled`：是否参与全库扫描
    /// - `from_config`：是否由配置文件同步
    ///
    /// # 返回值
    /// - `MeloResult<LibraryRootRecord>`：持久化后的根目录记录
    pub async fn upsert_library_root(
        &self,
        path: &str,
        name: Option<&str>,
        read_only: bool,
        enabled: bool,
        from_config: bool,
    ) -> MeloResult<LibraryRootRecord> {
        let normalized = Self::normalize_root_path(path);
        if normalized.is_empty() {
            return Err(MeloError::Message("library_root_path_empty".to_string()));
        }
        let clean_name = name
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        let pool = connect(&self.settings).await?;
        let now = crate::core::db::now_text();

        let existing =
            sqlx::query_scalar::<_, i64>("SELECT id FROM library_roots WHERE path = ? LIMIT 1")
                .bind(&normalized)
                .fetch_optional(&pool)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;

        let id = if let Some(id) = existing {
            if from_config {
                // 配置启动同步：仅补齐标记与只读收紧，不覆盖用户在 Web 端改过的名称或启用状态。
                sqlx::query(
                    "UPDATE library_roots
                     SET from_config = 1,
                         name = COALESCE(name, ?),
                         read_only = CASE WHEN ? != 0 THEN 1 ELSE read_only END,
                         updated_at = ?
                     WHERE id = ?",
                )
                .bind(&clean_name)
                .bind(i64::from(read_only))
                .bind(&now)
                .bind(id)
                .execute(&pool)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
            } else {
                sqlx::query(
                    "UPDATE library_roots
                     SET name = ?, read_only = ?, enabled = ?, updated_at = ?
                     WHERE id = ?",
                )
                .bind(&clean_name)
                .bind(i64::from(read_only))
                .bind(i64::from(enabled))
                .bind(&now)
                .bind(id)
                .execute(&pool)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
            }
            id
        } else {
            let result = sqlx::query(
                "INSERT INTO library_roots
                 (path, name, read_only, enabled, from_config, created_at, updated_at)
                 VALUES (?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(&normalized)
            .bind(&clean_name)
            .bind(i64::from(read_only))
            .bind(i64::from(enabled))
            .bind(i64::from(from_config))
            .bind(&now)
            .bind(&now)
            .execute(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
            result.last_insert_rowid()
        };

        self.get_library_root(id)
            .await?
            .ok_or_else(|| MeloError::Message(format!("library_root_not_found:{id}")))
    }

    /// 更新指定曲库根目录的名称、只读或启用状态。
    ///
    /// # 参数
    /// - `id`：根目录 ID
    /// - `name`：可选更新名称（`Some(None)` 清空名称）
    /// - `read_only`：可选更新只读开关
    /// - `enabled`：可选更新启用开关
    ///
    /// # 返回值
    /// - `MeloResult<LibraryRootRecord>`：更新后的记录
    pub async fn update_library_root(
        &self,
        id: i64,
        name: Option<Option<&str>>,
        read_only: Option<bool>,
        enabled: Option<bool>,
    ) -> MeloResult<LibraryRootRecord> {
        let current = self
            .get_library_root(id)
            .await?
            .ok_or_else(|| MeloError::Message(format!("library_root_not_found:{id}")))?;
        let next_name = match name {
            Some(value) => value
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            None => current.name,
        };
        let next_read_only = read_only.unwrap_or(current.read_only);
        let next_enabled = enabled.unwrap_or(current.enabled);
        let pool = connect(&self.settings).await?;
        let now = crate::core::db::now_text();

        sqlx::query(
            "UPDATE library_roots
             SET name = ?, read_only = ?, enabled = ?, updated_at = ?
             WHERE id = ?",
        )
        .bind(&next_name)
        .bind(i64::from(next_read_only))
        .bind(i64::from(next_enabled))
        .bind(&now)
        .bind(id)
        .execute(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        self.get_library_root(id)
            .await?
            .ok_or_else(|| MeloError::Message(format!("library_root_not_found:{id}")))
    }

    /// 删除已注册的曲库根目录，可选同步清理其下已索引歌曲（绝不删除磁盘原文件）。
    ///
    /// # 参数
    /// - `id`：根目录 ID
    /// - `prune_songs`：为 `true` 时从数据库移除该目录下的歌曲索引
    ///
    /// # 返回值
    /// - `MeloResult<u64>`：被移除的歌曲索引数
    pub async fn delete_library_root(&self, id: i64, prune_songs: bool) -> MeloResult<u64> {
        let Some(root) = self.get_library_root(id).await? else {
            return Err(MeloError::Message(format!("library_root_not_found:{id}")));
        };
        let mut pruned = 0u64;
        if prune_songs {
            let fingerprints = self
                .list_song_fingerprints_under_root(Path::new(&root.path))
                .await?;
            let ids: Vec<i64> = fingerprints.values().map(|fp| fp.song_id).collect();
            pruned = self.delete_songs_by_ids(&ids).await?;
        }
        let pool = connect(&self.settings).await?;
        sqlx::query("DELETE FROM library_roots WHERE id = ?")
            .bind(id)
            .execute(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(pruned)
    }

    /// 将 `config.toml` 中声明的 `[[library.roots]]` 幂等合并同步进数据库。
    ///
    /// # 参数
    /// - `roots`：配置声明的根目录列表
    ///
    /// # 返回值
    /// - `MeloResult<()>`：同步结果
    pub async fn sync_config_library_roots(&self, roots: &[LibraryRootConfig]) -> MeloResult<()> {
        for item in roots {
            let trimmed = item.path.trim();
            if trimmed.is_empty() {
                continue;
            }
            self.upsert_library_root(trimmed, item.name.as_deref(), item.read_only, true, true)
                .await?;
        }
        Ok(())
    }

    /// 回写指定根目录的最近扫描统计（若该路径在 `library_roots` 中已注册）。
    ///
    /// # 参数
    /// - `root_path`：目录路径
    /// - `stats`：本次扫描结果统计
    ///
    /// # 返回值
    /// - `MeloResult<()>`：写入结果
    pub async fn record_root_scan_result(
        &self,
        root_path: &str,
        stats: &RootScanStatsUpdate,
    ) -> MeloResult<()> {
        let normalized = Self::normalize_root_path(root_path);
        let pool = connect(&self.settings).await?;
        let now = crate::core::db::now_text();
        sqlx::query(
            "UPDATE library_roots
             SET last_scanned_at = ?,
                 last_scan_duration_ms = ?,
                 last_scan_added = ?,
                 last_scan_updated = ?,
                 last_scan_skipped = ?,
                 last_scan_pruned = ?,
                 last_scan_errors = ?,
                 last_scan_error_summary = ?,
                 updated_at = ?
             WHERE path = ?",
        )
        .bind(&now)
        .bind(stats.duration_ms)
        .bind(i64::try_from(stats.added).unwrap_or(i64::MAX))
        .bind(i64::try_from(stats.updated).unwrap_or(i64::MAX))
        .bind(i64::try_from(stats.skipped).unwrap_or(i64::MAX))
        .bind(i64::try_from(stats.pruned).unwrap_or(i64::MAX))
        .bind(i64::try_from(stats.errors).unwrap_or(i64::MAX))
        .bind(&stats.error_summary)
        .bind(&now)
        .bind(&normalized)
        .execute(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(())
    }

    /// 检查给定音频路径是否命中任何开启 `read_only = 1` 的曲库根目录。
    ///
    /// # 参数
    /// - `path`：目标音频文件路径
    ///
    /// # 返回值
    /// - `MeloResult<bool>`：命中只读根目录时返回 `true`
    pub async fn is_path_under_read_only_root(&self, path: &Path) -> MeloResult<bool> {
        let pool = connect(&self.settings).await?;
        let ro_paths =
            sqlx::query_scalar::<_, String>("SELECT path FROM library_roots WHERE read_only != 0")
                .fetch_all(&pool)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
        if ro_paths.is_empty() {
            return Ok(false);
        }

        let target_raw = path.to_string_lossy().into_owned();
        let target_canon = std::fs::canonicalize(path)
            .ok()
            .map(|p| p.to_string_lossy().into_owned());

        for root in ro_paths {
            let norm = Self::normalize_root_path(&root);
            if Self::path_is_under_root(&target_raw, &norm) {
                return Ok(true);
            }
            if let Some(canon) = &target_canon {
                let root_canon = std::fs::canonicalize(&norm)
                    .ok()
                    .map(|p| Self::normalize_root_path(&p.to_string_lossy()));
                if let Some(rc) = root_canon
                    && Self::path_is_under_root(canon, &rc)
                {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// 一次性查询指定根目录下全部已索引歌曲的文件指纹，用于增量扫描快速比对。
    ///
    /// # 参数
    /// - `root_path`：待扫描根目录
    ///
    /// # 返回值
    /// - `MeloResult<HashMap<String, SongFingerprint>>`：路径到指纹的映射表
    pub async fn list_song_fingerprints_under_root(
        &self,
        root_path: &Path,
    ) -> MeloResult<HashMap<String, SongFingerprint>> {
        let normalized = Self::normalize_root_path(&root_path.to_string_lossy());
        let (slash_pat, backslash_pat) = Self::root_like_patterns(&normalized);
        let pool = connect(&self.settings).await?;
        let rows = sqlx::query(
            "SELECT id, path, file_size, file_mtime
             FROM songs
             WHERE path = ?
                OR path LIKE ? ESCAPE '\\'
                OR path LIKE ? ESCAPE '\\'",
        )
        .bind(&normalized)
        .bind(slash_pat)
        .bind(backslash_pat)
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        let mut map = HashMap::with_capacity(rows.len());
        for row in rows {
            let path: String = row
                .try_get("path")
                .map_err(|err| MeloError::Message(err.to_string()))?;
            let fp = SongFingerprint {
                song_id: row
                    .try_get("id")
                    .map_err(|err| MeloError::Message(err.to_string()))?,
                file_size: row
                    .try_get("file_size")
                    .map_err(|err| MeloError::Message(err.to_string()))?,
                file_mtime: row
                    .try_get("file_mtime")
                    .map_err(|err| MeloError::Message(err.to_string()))?,
            };
            map.insert(path, fp);
        }
        Ok(map)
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
