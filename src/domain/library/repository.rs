use std::path::{Path, PathBuf};

use async_trait::async_trait;
use sqlx::{Row, SqlitePool};

use crate::core::config::settings::Settings;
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
        let artist_id = Self::ensure_artist(&pool, metadata.artist.as_deref()).await?;
        let album_id = Self::ensure_album(&pool, metadata.album.as_deref(), artist_id).await?;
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
                .fetch_optional(&pool)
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
            .execute(&pool)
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
            .execute(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
            result.last_insert_rowid()
        };

        if cover_path.is_some() || metadata.embedded_artwork.is_some() {
            Self::replace_artwork_ref(&pool, &self.settings, song_id, metadata, cover_path).await?;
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
