//! 曲目写入/更新、艺人专辑幂等建档、文件指纹计算、身份回填、移动重定位与批量删除。

use std::path::Path;

use sqlx::{SqliteConnection, SqlitePool};

use super::{FileStats, LibraryRepository, SongIdentityAnchor, db_error, io_error};
use crate::core::db::connection::connect;
use crate::core::error::{MeloError, MeloResult};
use crate::domain::library::assets::{find_cover, find_sidecar_lyrics_path};
use crate::domain::library::lyrics::{
    parse_lyrics_timeline, plain_lyrics_from_raw, timed_lines_to_json,
};
use crate::domain::library::metadata::SongMetadata;

impl LibraryRepository {
    /// 已持有 IMMEDIATE 写事务，查找和插入不会与其他扫描交叉。
    pub(super) async fn ensure_artist(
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
    pub(super) async fn ensure_album(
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
        let size = i64::try_from(audio.len()).map_err(db_error)?;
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
            .map_err(db_error)??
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
        let mut tx = pool.begin().await.map_err(db_error)?;
        let mut total_deleted = 0u64;

        for chunk in song_ids.chunks(400) {
            let placeholders = vec!["?"; chunk.len()].join(", ");
            let sql = format!("DELETE FROM songs WHERE id IN ({placeholders})");
            let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
            for id in chunk {
                query = query.bind(*id);
            }
            let result = query.execute(&mut *tx).await.map_err(db_error)?;
            total_deleted = total_deleted.saturating_add(result.rows_affected());
        }

        // 顺手清理不再被任何歌曲引用的孤立专辑与艺术家。
        sqlx::query("DELETE FROM albums WHERE id NOT IN (SELECT DISTINCT album_id FROM songs WHERE album_id IS NOT NULL)")
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        sqlx::query(
            "DELETE FROM artists
             WHERE id NOT IN (SELECT DISTINCT artist_id FROM songs WHERE artist_id IS NOT NULL)
               AND id NOT IN (SELECT DISTINCT album_artist_id FROM albums WHERE album_artist_id IS NOT NULL)",
        )
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;

        tx.commit().await.map_err(db_error)?;
        Ok(total_deleted)
    }
}
