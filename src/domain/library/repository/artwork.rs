use super::{ArtworkRefRecord, LibraryRepository, db_error, io_error};
use crate::core::db::connection::connect;
use crate::core::error::{MeloError, MeloResult};
use crate::domain::library::assets::{find_cover, read_asset};
use crate::domain::library::cover_cache::{CoverBytes, CoverCache, StoredCover};
use crate::domain::library::lofty_reader::LoftyMetadataReader;
use crate::domain::library::metadata::{MetadataReader, SongMetadata};
use sqlx::{Row, SqliteConnection};
use std::path::Path;
const MAX_COVER_BYTES: u64 = 16 * 1024 * 1024;

impl LibraryRepository {
    async fn cover_cache(&self) -> MeloResult<CoverCache> {
        let mut cache = CoverCache::from_settings(&self.settings);
        let path = std::path::absolute(cache.root()).map_err(io_error)?;
        if self.is_path_under_read_only_root(&path).await? {
            cache.disable_writes();
        }
        Ok(cache)
    }

    /// 文件读写先于 SQLite 写事务，失败时保留上个版本的歌曲和封面引用。
    pub(super) async fn prepare_cover(
        &self,
        metadata: &SongMetadata,
        cover: Option<&Path>,
    ) -> MeloResult<Option<StoredCover>> {
        let path = cover.map(Path::to_owned);
        let embedded = if path.is_none() {
            metadata.embedded_artwork.clone()
        } else {
            None
        };
        if path.is_none() && embedded.is_none() {
            return Ok(None);
        }
        let cache = self.cover_cache().await?;
        tokio::task::spawn_blocking(move || {
            let bytes = match (path, embedded) {
                (Some(path), _) => read_asset(&path, MAX_COVER_BYTES)?,
                (_, Some(artwork)) => artwork.bytes,
                _ => return Ok(None),
            };
            cache.store_bytes(&bytes, None).map(Some)
        })
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?
    }

    /// 返回本地只读覆盖层根目录（位于数据库同级 `overlays/songs` 下，绝不触碰原曲库目录）。
    pub fn overlay_root_dir(&self) -> std::path::PathBuf {
        self.settings
            .database
            .path
            .as_std_path()
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("overlays")
            .join("songs")
    }

    /// 将指定曲目的封面关联至 `BlobStore` 覆盖层并刷新 `artwork_refs`（`source_kind = 'overlay'`）。
    ///
    /// # 参数
    /// - `song_id`：目标歌曲 ID
    /// - `blob_sha256`：已存入 `BlobStore` 的内容 SHA-256
    /// - `bytes`：图片原始字节
    ///
    /// # 返回值
    /// - `MeloResult<ArtworkRefRecord>`：更新后的封面引用记录
    pub async fn set_song_artwork_blob_overlay(
        &self,
        song_id: i64,
        blob_sha256: &str,
        bytes: Vec<u8>,
    ) -> MeloResult<ArtworkRefRecord> {
        let cache = self.cover_cache().await?;
        let stored = tokio::task::spawn_blocking(move || cache.store_bytes(&bytes, None))
            .await
            .map_err(|err| MeloError::Message(err.to_string()))??;
        if !stored.mime.starts_with("image/") {
            return Err(MeloError::Message("invalid_cover_image".into()));
        }
        let pool = connect(&self.settings).await?;
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.map_err(db_error)?;
        sqlx::query("DELETE FROM artwork_refs WHERE owner_kind = 'song' AND owner_id = ?")
            .bind(song_id)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        let source_path = format!("blob://{blob_sha256}");
        let byte_size = stored.byte_size as i64;
        let width = stored.width.map(i64::from);
        let height = stored.height.map(i64::from);
        sqlx::query(
            "INSERT INTO artwork_refs
             (owner_kind, owner_id, source_kind, source_path, embedded_song_id, mime, cache_path, hash, byte_size, width, height, updated_at)
             VALUES ('song', ?, 'overlay', ?, NULL, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(song_id)
        .bind(&source_path)
        .bind(&stored.mime)
        .bind(&stored.relative_path)
        .bind(&stored.hash)
        .bind(byte_size)
        .bind(width)
        .bind(height)
        .bind(crate::core::db::now_text())
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(ArtworkRefRecord {
            source_kind: "overlay".to_string(),
            source_path: Some(source_path),
            cache_path: Some(stored.relative_path),
            hash: Some(stored.hash),
            mime: Some(stored.mime),
            byte_size: Some(byte_size),
            width,
            height,
        })
    }

    /// 清除指定曲目的 `overlay` 封面引用（供显式改存 sidecar / embedded 或回写时调用）。
    pub async fn clear_song_artwork_overlay_ref(&self, song_id: i64) -> MeloResult<()> {
        let pool = connect(&self.settings).await?;
        sqlx::query(
            "DELETE FROM artwork_refs WHERE owner_kind = 'song' AND owner_id = ? AND source_kind = 'overlay'",
        )
        .bind(song_id)
        .execute(&pool)
        .await
        .map_err(db_error)?;
        Ok(())
    }

    pub(super) async fn replace_artwork_ref(
        conn: &mut SqliteConnection,
        song_id: i64,
        cover_path: Option<&Path>,
        stored: Option<StoredCover>,
    ) -> MeloResult<()> {
        // 保留用户显式保存在本地覆盖层的封面，避免常规后台扫描将其静默抹掉。
        let existing_kind = sqlx::query_scalar::<_, String>(
            "SELECT source_kind FROM artwork_refs WHERE owner_kind = 'song' AND owner_id = ? LIMIT 1",
        )
        .bind(song_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(db_error)?;
        if existing_kind.as_deref() == Some("overlay") {
            return Ok(());
        }

        sqlx::query("DELETE FROM artwork_refs WHERE owner_kind = 'song' AND owner_id = ?")
            .bind(song_id)
            .execute(&mut *conn)
            .await
            .map_err(db_error)?;
        if let Some(stored) = stored {
            sqlx::query(
                "INSERT INTO artwork_refs
                 (owner_kind, owner_id, source_kind, source_path, embedded_song_id, mime, cache_path, hash, byte_size, width, height, updated_at)
                 VALUES ('song', ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")
                .bind(song_id)
                .bind(if cover_path.is_some() { "sidecar" } else { "embedded" })
                .bind(cover_path.map(|path| path.to_string_lossy().into_owned()))
                .bind(cover_path.is_none().then_some(song_id))
                .bind(stored.mime)
                .bind(stored.relative_path)
                .bind(stored.hash)
                .bind(stored.byte_size as i64)
                .bind(stored.width.map(i64::from))
                .bind(stored.height.map(i64::from))
                .bind(crate::core::db::now_text())
                .execute(conn).await.map_err(db_error)?;
        }
        Ok(())
    }

    /// 按归属类型与 ID 查询封面引用。
    pub async fn artwork_ref(
        &self,
        owner_kind: &str,
        owner_id: i64,
    ) -> MeloResult<Option<ArtworkRefRecord>> {
        let pool = connect(&self.settings).await?;
        let row = sqlx::query(
            "SELECT source_kind, source_path, cache_path, hash, mime, byte_size, width, height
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
                byte_size: row.try_get("byte_size")?,
                width: row.try_get("width")?,
                height: row.try_get("height")?,
            })
        })
        .transpose()
        .map_err(|err: sqlx::Error| MeloError::Message(err.to_string()))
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
        let thumbnail = size.trim().eq_ignore_ascii_case("thumb");
        let cache = self.cover_cache().await?;
        let reader = cache.clone();
        let cached = record.clone();
        let hit = tokio::task::spawn_blocking(move || -> MeloResult<Option<CoverBytes>> {
            let Some(path) = cached.cache_path.as_deref() else {
                return Ok(None);
            };
            if !reader.absolute_path(path).is_file() {
                return Ok(None);
            }
            let cover = if thumbnail {
                let Some(hash) = cached.hash.as_deref() else {
                    return Ok(None);
                };
                reader.read_or_create_thumb(hash, path)?
            } else {
                reader.read_full(path, None)?
            };
            Ok(Some(cover))
        })
        .await
        .map_err(|err| MeloError::Message(err.to_string()))??;
        if let Some(hit) = hit {
            return Ok(hit.mime.starts_with("image/").then_some(hit));
        }
        let pool = connect(&self.settings).await?;
        let Some(path) = sqlx::query_scalar::<_, String>("SELECT path FROM songs WHERE id = ?")
            .bind(song_id)
            .fetch_optional(&pool)
            .await
            .map_err(db_error)?
        else {
            return Ok(None);
        };
        let old_hash = record.hash.clone();
        // 若封面来源于 BlobStore 覆盖层（blob://<sha256>），先在异步上下文通过 OpenDAL 取出原图字节。
        let overlay_blob_bytes = if record.source_kind == "overlay"
            && let Some(sha) = record
                .source_path
                .as_deref()
                .and_then(|s| s.strip_prefix("blob://"))
        {
            crate::domain::storage::BlobStore::from_settings(&self.settings)
                .read_blob(sha)
                .await?
                .map(|(_, bytes)| bytes)
        } else {
            None
        };
        let overlay_root = self.overlay_root_dir();
        let rebuilt = tokio::task::spawn_blocking(
            move || -> MeloResult<Option<(CoverBytes, StoredCover)>> {
                let audio = Path::new(&path);
                let bytes = if let Some(blob_bytes) = overlay_blob_bytes {
                    blob_bytes
                } else if record.source_kind == "overlay" {
                    let Some(source) = record.source_path.as_deref() else {
                        return Ok(None);
                    };
                    let source_path = Path::new(source);
                    if !source_path.starts_with(&overlay_root) {
                        return Ok(None);
                    }
                    read_asset(source_path, MAX_COVER_BYTES)?
                } else if let Some(source) = record.source_path.as_deref() {
                    // 必须仍是同目录下的受支持封面；不将索引里的旧路径当成读取权限。
                    if find_cover(audio).as_deref() != Some(Path::new(source)) {
                        return Ok(None);
                    }
                    read_asset(Path::new(source), MAX_COVER_BYTES)?
                } else if record.source_kind == "embedded" {
                    let Some(artwork) = LoftyMetadataReader.read(audio)?.embedded_artwork else {
                        return Ok(None);
                    };
                    artwork.bytes
                } else {
                    return Ok(None);
                };
                let stored = cache.store_bytes(&bytes, None)?;
                if !stored.mime.starts_with("image/") {
                    return Ok(None);
                }
                let result = if thumbnail {
                    cache.thumb_from_bytes(&stored.hash, &bytes)?
                } else {
                    CoverBytes {
                        bytes,
                        mime: stored.mime.clone(),
                        hash: Some(stored.hash.clone()),
                    }
                };
                Ok(Some((result, stored)))
            },
        )
        .await
        .map_err(|err| MeloError::Message(err.to_string()))??;
        let Some((cover, stored)) = rebuilt else {
            return Ok(None);
        };
        // 并发重扫更新引用后，不得由旧请求覆盖新封面。
        sqlx::query(
            "UPDATE artwork_refs
             SET cache_path = ?, hash = ?, mime = ?, byte_size = ?, width = ?, height = ?, updated_at = ?
             WHERE owner_kind = 'song' AND owner_id = ? AND hash IS ?",
        )
        .bind(&stored.relative_path)
        .bind(&stored.hash)
        .bind(&stored.mime)
        .bind(stored.byte_size as i64)
        .bind(stored.width.map(i64::from))
        .bind(stored.height.map(i64::from))
        .bind(crate::core::db::now_text())
        .bind(song_id)
        .bind(old_hash)
        .execute(&pool)
        .await
        .map_err(db_error)?;
        Ok(Some(cover))
    }

    /// 列出库中仍被引用的封面 hash。
    pub async fn list_artwork_hashes(&self) -> MeloResult<Vec<String>> {
        let pool = connect(&self.settings).await?;
        sqlx::query_scalar::<_, String>("SELECT hash FROM artwork_refs WHERE hash IS NOT NULL")
            .fetch_all(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))
    }
}
