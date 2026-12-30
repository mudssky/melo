//! 曲库浏览视图查询（全部歌曲、艺人/专辑列表与详情、汇总统计、单曲详情、偏好与歌词更新）。

use sqlx::Row;

use super::{
    AlbumDetailRecord, AlbumSummaryRecord, ArtistDetailRecord, ArtistSummaryRecord,
    LibraryRepository, LibraryStatsRecord, SongPreferenceRecord, SongRecord, TrackContentRecord,
    db_error,
};
use crate::core::db::connection::connect;
use crate::core::error::{MeloError, MeloResult};
use crate::domain::library::lyrics::plain_lyrics_from_raw;

impl LibraryRepository {
    /// 列出全部歌曲摘要（单次 JOIN 查询，无 N+1）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<Vec<SongRecord>>`：歌曲列表
    pub async fn list_songs(&self) -> MeloResult<Vec<SongRecord>> {
        let pool = connect(&self.settings).await?;
        sqlx::query_as::<_, SongRecord>(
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
        .map_err(db_error)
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
        .map_err(db_error)?;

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
            .map_err(db_error)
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
        .map_err(db_error)?;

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
        .map_err(db_error)?;

        let mut previews_by_album: std::collections::HashMap<i64, Vec<String>> =
            std::collections::HashMap::new();
        for prow in preview_rows {
            let album_id: i64 = prow.try_get("album_id").map_err(db_error)?;
            let title: String = prow.try_get("title").map_err(db_error)?;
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
            .map_err(db_error)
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
            .map_err(db_error)? as u64;
        let artists = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM artists")
            .fetch_one(&pool)
            .await
            .map_err(db_error)? as u64;
        let albums = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM albums")
            .fetch_one(&pool)
            .await
            .map_err(db_error)? as u64;
        let favorites =
            sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM songs WHERE is_favorite != 0")
                .fetch_one(&pool)
                .await
                .map_err(db_error)? as u64;

        Ok(LibraryStatsRecord {
            songs,
            artists,
            albums,
            favorites,
        })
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
        .map_err(db_error)?;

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
        .map_err(db_error)?;

        if result.rows_affected() == 0 {
            return Err(MeloError::SongNotFound(song_id));
        }
        Ok(())
    }
}
