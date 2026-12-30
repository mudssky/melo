use serde::{Deserialize, Serialize};
use sqlx::{Row, SqliteConnection};
use utoipa::ToSchema;

use crate::core::config::settings::{AssetSaveStrategy, MetadataSaveStrategy};
use crate::core::db::connection::connect;
use crate::core::error::{MeloError, MeloResult};
use crate::domain::library::metadata::SongMetadata;
use crate::domain::library::repository::{LibraryRepository, db_error};

/// 单曲基础元数据本地覆盖层字段补丁（仅包含用户在 SQLite 覆盖层中覆写过的字段）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct MetadataOverlayPatch {
    /// 覆写的歌曲标题。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// 覆写的艺人名。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    /// 覆写的专辑名。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    /// 覆写的流派。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub genre: Option<String>,
    /// 覆写的曲目号。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track_no: Option<u32>,
    /// 覆写的碟片号。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disc_no: Option<u32>,
}

impl MetadataOverlayPatch {
    /// 判断补丁是否所有字段均为空。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `bool`：全空时为 `true`
    pub fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.artist.is_none()
            && self.album.is_none()
            && self.genre.is_none()
            && self.track_no.is_none()
            && self.disc_no.is_none()
    }
}

/// 一条已持久化的单曲基础元数据覆盖层记录。
#[derive(Debug, Clone)]
pub struct SongMetadataOverlayRecord {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 当前生效的歌曲标题（用于清单展示）。
    pub song_title: String,
    /// 当前生效的艺人名（用于清单展示）。
    pub song_artist: Option<String>,
    /// 音频文件磁盘路径。
    pub audio_path: String,
    /// 覆盖层字段补丁。
    pub patch: MetadataOverlayPatch,
    /// 最近更新时间（RFC3339）。
    pub updated_at: String,
}

/// 当前生效的歌曲信息保存策略快照（SQLite 持久化配置优先，未设置项回落 `config.toml`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct LibraryEditPolicy {
    /// 基础元数据（标题/艺人/专辑/流派）默认保存策略。
    pub metadata_save_strategy: MetadataSaveStrategy,
    /// 封面默认保存策略。
    pub cover_save_strategy: AssetSaveStrategy,
    /// 歌词默认保存策略。
    pub lyrics_save_strategy: AssetSaveStrategy,
}

/// 更新歌曲信息默认保存策略的部分补丁入参（仅更新提供的字段）。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct UpdateLibraryEditPolicyInput {
    /// 可选更新基础元数据默认保存策略（`overlay` / `embedded`）。
    #[serde(default)]
    pub metadata_save_strategy: Option<MetadataSaveStrategy>,
    /// 可选更新封面默认保存策略（`sidecar` / `embedded` / `follow`）。
    #[serde(default)]
    pub cover_save_strategy: Option<AssetSaveStrategy>,
    /// 可选更新歌词默认保存策略（`sidecar` / `embedded` / `follow`）。
    #[serde(default)]
    pub lyrics_save_strategy: Option<AssetSaveStrategy>,
}

/// 规范化可选文本字段：剔除首尾空白，空串视为 `None`。
fn normalize_opt_text(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

impl LibraryRepository {
    /// 读取当前生效的歌曲信息保存策略（SQLite 持久化值优先，缺省回落 `Settings.library`）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<LibraryEditPolicy>`：生效中的三类保存策略
    pub async fn get_edit_policy(&self) -> MeloResult<LibraryEditPolicy> {
        let pool = connect(&self.settings).await?;
        let row = sqlx::query(
            "SELECT metadata_save_strategy, cover_save_strategy, lyrics_save_strategy
             FROM library_edit_preferences
             WHERE id = 1
             LIMIT 1",
        )
        .fetch_optional(&pool)
        .await
        .map_err(db_error)?;

        let mut policy = LibraryEditPolicy {
            metadata_save_strategy: self.settings.library.metadata_save_strategy,
            cover_save_strategy: self.settings.library.cover_save_strategy,
            lyrics_save_strategy: self.settings.library.lyrics_save_strategy,
        };

        if let Some(row) = row {
            if let Some(raw) = row
                .try_get::<Option<String>, _>("metadata_save_strategy")
                .map_err(db_error)?
                && let Some(parsed) = MetadataSaveStrategy::parse(&raw)
            {
                policy.metadata_save_strategy = parsed;
            }
            if let Some(raw) = row
                .try_get::<Option<String>, _>("cover_save_strategy")
                .map_err(db_error)?
                && let Some(parsed) = AssetSaveStrategy::parse(&raw)
            {
                policy.cover_save_strategy = parsed;
            }
            if let Some(raw) = row
                .try_get::<Option<String>, _>("lyrics_save_strategy")
                .map_err(db_error)?
                && let Some(parsed) = AssetSaveStrategy::parse(&raw)
            {
                policy.lyrics_save_strategy = parsed;
            }
        }

        Ok(policy)
    }

    /// 持久化更新歌曲信息默认保存策略（纯 SQLite 写入，不受 `library.read_only` 限制）。
    ///
    /// # 参数
    /// - `input`：待更新的保存策略补丁（支持单字段局部更新）
    ///
    /// # 返回值
    /// - `MeloResult<LibraryEditPolicy>`：更新后的完整生效策略
    pub async fn upsert_edit_policy(
        &self,
        input: &UpdateLibraryEditPolicyInput,
    ) -> MeloResult<LibraryEditPolicy> {
        let mut current = self.get_edit_policy().await?;
        if let Some(v) = input.metadata_save_strategy {
            current.metadata_save_strategy = v;
        }
        if let Some(v) = input.cover_save_strategy {
            current.cover_save_strategy = v;
        }
        if let Some(v) = input.lyrics_save_strategy {
            current.lyrics_save_strategy = v;
        }

        let pool = connect(&self.settings).await?;
        let now = crate::core::db::now_text();
        sqlx::query(
            "INSERT INTO library_edit_preferences (
                 id, metadata_save_strategy, cover_save_strategy, lyrics_save_strategy, updated_at
             ) VALUES (1, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET
                 metadata_save_strategy = excluded.metadata_save_strategy,
                 cover_save_strategy = excluded.cover_save_strategy,
                 lyrics_save_strategy = excluded.lyrics_save_strategy,
                 updated_at = excluded.updated_at",
        )
        .bind(current.metadata_save_strategy.as_str())
        .bind(current.cover_save_strategy.as_str())
        .bind(current.lyrics_save_strategy.as_str())
        .bind(&now)
        .execute(&pool)
        .await
        .map_err(db_error)?;

        Ok(current)
    }

    /// 查询单首歌曲的基础元数据本地覆盖层补丁。
    ///
    /// # 参数
    /// - `song_id`：歌曲 ID
    ///
    /// # 返回值
    /// - `MeloResult<Option<MetadataOverlayPatch>>`：存在覆盖层时返回字段补丁
    pub async fn get_song_metadata_overlay(
        &self,
        song_id: i64,
    ) -> MeloResult<Option<MetadataOverlayPatch>> {
        let pool = connect(&self.settings).await?;
        let mut conn = pool.acquire().await.map_err(db_error)?;
        Self::load_metadata_overlay_by_song_id(&mut conn, song_id).await
    }

    /// 在已有事务/连接内按路径读取歌曲已存在的基础元数据覆盖层（供扫描重索引时自动保留覆盖层）。
    pub(crate) async fn load_metadata_overlay_by_path(
        conn: &mut SqliteConnection,
        path_text: &str,
    ) -> MeloResult<Option<MetadataOverlayPatch>> {
        let row = sqlx::query(
            "SELECT o.title, o.artist, o.album, o.genre, o.track_no, o.disc_no
             FROM song_metadata_overlays o
             JOIN songs s ON s.id = o.song_id
             WHERE s.path = ?
             LIMIT 1",
        )
        .bind(path_text)
        .fetch_optional(conn)
        .await
        .map_err(db_error)?;

        row.as_ref()
            .map(Self::row_to_metadata_overlay_patch)
            .transpose()
    }

    /// 在已有事务/连接内按歌曲 ID 读取基础元数据覆盖层。
    pub(crate) async fn load_metadata_overlay_by_song_id(
        conn: &mut SqliteConnection,
        song_id: i64,
    ) -> MeloResult<Option<MetadataOverlayPatch>> {
        let row = sqlx::query(
            "SELECT title, artist, album, genre, track_no, disc_no
             FROM song_metadata_overlays
             WHERE song_id = ?
             LIMIT 1",
        )
        .bind(song_id)
        .fetch_optional(conn)
        .await
        .map_err(db_error)?;

        row.as_ref()
            .map(Self::row_to_metadata_overlay_patch)
            .transpose()
    }

    fn row_to_metadata_overlay_patch(
        row: &sqlx::sqlite::SqliteRow,
    ) -> MeloResult<MetadataOverlayPatch> {
        Ok(MetadataOverlayPatch {
            title: row.try_get("title").map_err(db_error)?,
            artist: row.try_get("artist").map_err(db_error)?,
            album: row.try_get("album").map_err(db_error)?,
            genre: row.try_get("genre").map_err(db_error)?,
            track_no: row
                .try_get::<Option<i64>, _>("track_no")
                .map_err(db_error)?
                .and_then(|v| u32::try_from(v).ok()),
            disc_no: row
                .try_get::<Option<i64>, _>("disc_no")
                .map_err(db_error)?
                .and_then(|v| u32::try_from(v).ok()),
        })
    }

    /// 将已有覆盖层字段叠加到扫描出的 `SongMetadata` 上，确保增量/全量扫描不会冲掉本地覆盖层。
    ///
    /// # 参数
    /// - `scanned`：刚从音频文件读取到的元数据
    /// - `overlay`：数据库中已保存的覆盖层补丁
    ///
    /// # 返回值
    /// - `SongMetadata`：合并覆盖层后的有效元数据
    pub(crate) fn merge_scanned_with_overlay(
        scanned: &SongMetadata,
        overlay: &MetadataOverlayPatch,
    ) -> SongMetadata {
        let mut merged = scanned.clone();
        if let Some(ref title) = overlay.title {
            merged.title = title.clone();
        }
        if let Some(ref artist) = overlay.artist {
            merged.artist = Some(artist.clone());
        }
        if let Some(ref album) = overlay.album {
            merged.album = Some(album.clone());
        }
        if let Some(ref genre) = overlay.genre {
            merged.genre = Some(genre.clone());
        }
        if let Some(track_no) = overlay.track_no {
            merged.track_no = Some(track_no);
        }
        if let Some(disc_no) = overlay.disc_no {
            merged.disc_no = Some(disc_no);
        }
        merged
    }

    /// 将单曲基础元数据补丁写入 SQLite 本地覆盖层并即时更新 `songs` / `artists` / `albums` 索引，
    /// 绝不触碰原音频文件或磁盘路径。
    ///
    /// # 参数
    /// - `song_id`：目标歌曲 ID
    /// - `patch`：本次修改的基础元数据补丁（仅 `Some(...)` 字段会写入覆盖层）
    ///
    /// # 返回值
    /// - `MeloResult<()>`：写入结果
    pub async fn apply_song_metadata_overlay(
        &self,
        song_id: i64,
        patch: &MetadataOverlayPatch,
    ) -> MeloResult<()> {
        let clean = MetadataOverlayPatch {
            title: normalize_opt_text(patch.title.as_deref()),
            artist: normalize_opt_text(patch.artist.as_deref()),
            album: normalize_opt_text(patch.album.as_deref()),
            genre: normalize_opt_text(patch.genre.as_deref()),
            track_no: patch.track_no,
            disc_no: patch.disc_no,
        };
        if clean.is_empty() {
            return Ok(());
        }

        let pool = connect(&self.settings).await?;
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.map_err(db_error)?;

        let current_row = sqlx::query(
            "SELECT s.title, s.artist_id, s.album_id, s.genre, s.track_no, s.disc_no,
                    a.name AS artist, al.title AS album, al.year AS album_year
             FROM songs s
             LEFT JOIN artists a ON a.id = s.artist_id
             LEFT JOIN albums al ON al.id = s.album_id
             WHERE s.id = ?
             LIMIT 1",
        )
        .bind(song_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?
        .ok_or(MeloError::SongNotFound(song_id))?;

        let existing_overlay = Self::load_metadata_overlay_by_song_id(&mut tx, song_id)
            .await?
            .unwrap_or_default();
        let merged_overlay = MetadataOverlayPatch {
            title: clean.title.clone().or(existing_overlay.title),
            artist: clean.artist.clone().or(existing_overlay.artist),
            album: clean.album.clone().or(existing_overlay.album),
            genre: clean.genre.clone().or(existing_overlay.genre),
            track_no: clean.track_no.or(existing_overlay.track_no),
            disc_no: clean.disc_no.or(existing_overlay.disc_no),
        };

        let now = crate::core::db::now_text();
        sqlx::query(
            "INSERT INTO song_metadata_overlays (
                 song_id, title, artist, album, genre, track_no, disc_no, created_at, updated_at
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(song_id) DO UPDATE SET
                 title = excluded.title,
                 artist = excluded.artist,
                 album = excluded.album,
                 genre = excluded.genre,
                 track_no = excluded.track_no,
                 disc_no = excluded.disc_no,
                 updated_at = excluded.updated_at",
        )
        .bind(song_id)
        .bind(&merged_overlay.title)
        .bind(&merged_overlay.artist)
        .bind(&merged_overlay.album)
        .bind(&merged_overlay.genre)
        .bind(merged_overlay.track_no.map(i64::from))
        .bind(merged_overlay.disc_no.map(i64::from))
        .bind(&now)
        .bind(&now)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;

        let current_title: String = current_row.try_get("title").map_err(db_error)?;
        let current_artist_id: Option<i64> = current_row.try_get("artist_id").map_err(db_error)?;
        let current_album_id: Option<i64> = current_row.try_get("album_id").map_err(db_error)?;
        let current_album_title: Option<String> = current_row.try_get("album").map_err(db_error)?;
        let current_album_year: Option<i32> =
            current_row.try_get("album_year").map_err(db_error)?;
        let current_genre: Option<String> = current_row.try_get("genre").map_err(db_error)?;
        let current_track_no: Option<i64> = current_row.try_get("track_no").map_err(db_error)?;
        let current_disc_no: Option<i64> = current_row.try_get("disc_no").map_err(db_error)?;

        let next_title = clean.title.unwrap_or(current_title);
        let next_artist_id = match clean.artist.as_deref() {
            Some(name) => Self::ensure_artist(&mut tx, Some(name)).await?,
            None => current_artist_id,
        };
        let next_album_id = if let Some(ref album_title) = clean.album {
            let meta_for_album = SongMetadata {
                title: next_title.clone(),
                artist: None,
                album: Some(album_title.clone()),
                album_artist: None,
                year: current_album_year,
                track_no: None,
                disc_no: None,
                duration_seconds: None,
                genre: None,
                lyrics: None,
                lyrics_source_kind: crate::domain::library::metadata::LyricsSourceKind::None,
                lyrics_format: None,
                embedded_artwork: None,
                format: None,
                bitrate: None,
                sample_rate: None,
                bit_depth: None,
                channels: None,
                acoustid_id: None,
                acoustid_fingerprint: None,
                ..Default::default()
            };
            Self::ensure_album(&mut tx, &meta_for_album, next_artist_id).await?
        } else if clean.artist.is_some()
            && let Some(ref existing_album) = current_album_title
        {
            // 若用户改了艺人且原本归属某专辑，仅保持现有专辑归属不强行拆分合辑
            let _ = existing_album;
            current_album_id
        } else {
            current_album_id
        };
        let next_genre = clean.genre.or(current_genre);
        let next_track_no = clean.track_no.map(i64::from).or(current_track_no);
        let next_disc_no = clean.disc_no.map(i64::from).or(current_disc_no);

        sqlx::query(
            "UPDATE songs
             SET title = ?, artist_id = ?, album_id = ?, genre = ?,
                 track_no = ?, disc_no = ?, updated_at = ?
             WHERE id = ?",
        )
        .bind(&next_title)
        .bind(next_artist_id)
        .bind(next_album_id)
        .bind(&next_genre)
        .bind(next_track_no)
        .bind(next_disc_no)
        .bind(&now)
        .bind(song_id)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;

        tx.commit().await.map_err(db_error)?;
        Ok(())
    }

    /// 清除某首歌已写回音频本体的基础元数据覆盖层字段；若所有字段均已清空则删除整行。
    ///
    /// # 参数
    /// - `song_id`：歌曲 ID
    /// - `written`：本次已成功写回音频本体的字段集合
    ///
    /// # 返回值
    /// - `MeloResult<()>`：清理结果
    pub async fn clear_song_metadata_overlay_fields(
        &self,
        song_id: i64,
        written: &MetadataOverlayPatch,
    ) -> MeloResult<()> {
        let pool = connect(&self.settings).await?;
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.map_err(db_error)?;
        let Some(existing) = Self::load_metadata_overlay_by_song_id(&mut tx, song_id).await? else {
            return Ok(());
        };
        let remaining = MetadataOverlayPatch {
            title: if written.title.is_some() {
                None
            } else {
                existing.title
            },
            artist: if written.artist.is_some() {
                None
            } else {
                existing.artist
            },
            album: if written.album.is_some() {
                None
            } else {
                existing.album
            },
            genre: if written.genre.is_some() {
                None
            } else {
                existing.genre
            },
            track_no: if written.track_no.is_some() {
                None
            } else {
                existing.track_no
            },
            disc_no: if written.disc_no.is_some() {
                None
            } else {
                existing.disc_no
            },
        };
        if remaining.is_empty() {
            sqlx::query("DELETE FROM song_metadata_overlays WHERE song_id = ?")
                .bind(song_id)
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
        } else {
            let now = crate::core::db::now_text();
            sqlx::query(
                "UPDATE song_metadata_overlays
                 SET title = ?, artist = ?, album = ?, genre = ?,
                     track_no = ?, disc_no = ?, updated_at = ?
                 WHERE song_id = ?",
            )
            .bind(&remaining.title)
            .bind(&remaining.artist)
            .bind(&remaining.album)
            .bind(&remaining.genre)
            .bind(remaining.track_no.map(i64::from))
            .bind(remaining.disc_no.map(i64::from))
            .bind(&now)
            .bind(song_id)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        }
        tx.commit().await.map_err(db_error)?;
        Ok(())
    }

    /// 删除指定歌曲的全部基础元数据覆盖层记录。
    ///
    /// # 参数
    /// - `song_id`：歌曲 ID
    ///
    /// # 返回值
    /// - `MeloResult<()>`：删除结果
    pub async fn clear_song_metadata_overlay(&self, song_id: i64) -> MeloResult<()> {
        let pool = connect(&self.settings).await?;
        sqlx::query("DELETE FROM song_metadata_overlays WHERE song_id = ?")
            .bind(song_id)
            .execute(&pool)
            .await
            .map_err(db_error)?;
        Ok(())
    }

    /// 列出全部待同步的单曲基础元数据覆盖层记录。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<Vec<SongMetadataOverlayRecord>>`：覆盖层记录列表
    pub async fn list_song_metadata_overlays(&self) -> MeloResult<Vec<SongMetadataOverlayRecord>> {
        let pool = connect(&self.settings).await?;
        let rows = sqlx::query(
            "SELECT o.song_id, o.title, o.artist, o.album, o.genre, o.track_no, o.disc_no,
                    o.updated_at, s.title AS song_title, a.name AS song_artist, s.path
             FROM song_metadata_overlays o
             JOIN songs s ON s.id = o.song_id
             LEFT JOIN artists a ON a.id = s.artist_id
             ORDER BY o.updated_at DESC, o.song_id ASC",
        )
        .fetch_all(&pool)
        .await
        .map_err(db_error)?;

        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let patch = Self::row_to_metadata_overlay_patch(&row)?;
            if patch.is_empty() {
                continue;
            }
            out.push(SongMetadataOverlayRecord {
                song_id: row.try_get("song_id").map_err(db_error)?,
                song_title: row.try_get("song_title").map_err(db_error)?,
                song_artist: row.try_get("song_artist").map_err(db_error)?,
                audio_path: row.try_get("path").map_err(db_error)?,
                patch,
                updated_at: row.try_get("updated_at").map_err(db_error)?,
            });
        }
        Ok(out)
    }
}
