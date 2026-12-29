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

    pub(super) async fn replace_artwork_ref(
        conn: &mut SqliteConnection,
        song_id: i64,
        cover_path: Option<&Path>,
        stored: Option<StoredCover>,
    ) -> MeloResult<()> {
        sqlx::query("DELETE FROM artwork_refs WHERE owner_kind = 'song' AND owner_id = ?")
            .bind(song_id)
            .execute(&mut *conn)
            .await
            .map_err(db_error)?;
        if let Some(stored) = stored {
            sqlx::query(
                "INSERT INTO artwork_refs
                 (owner_kind, owner_id, source_kind, source_path, embedded_song_id, mime, cache_path, hash, updated_at)
                 VALUES ('song', ?, ?, ?, ?, ?, ?, ?, ?)")
                .bind(song_id)
                .bind(if cover_path.is_some() { "sidecar" } else { "embedded" })
                .bind(cover_path.map(|path| path.to_string_lossy().into_owned()))
                .bind(cover_path.is_none().then_some(song_id))
                .bind(stored.mime).bind(stored.relative_path).bind(stored.hash)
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
        let rebuilt = tokio::task::spawn_blocking(
            move || -> MeloResult<Option<(CoverBytes, StoredCover)>> {
                let audio = Path::new(&path);
                let bytes = if let Some(source) = record.source_path.as_deref() {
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
            "UPDATE artwork_refs SET cache_path = ?, hash = ?, mime = ?, updated_at = ?
             WHERE owner_kind = 'song' AND owner_id = ? AND hash IS ?",
        )
        .bind(&stored.relative_path)
        .bind(&stored.hash)
        .bind(&stored.mime)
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
