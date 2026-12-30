use std::collections::{HashMap, HashSet};

use async_trait::async_trait;
use sqlx::{QueryBuilder, Row};

use crate::core::config::settings::Settings;
use crate::core::db::connection::connect;
use crate::core::db::traits::PlaylistStore;
use crate::core::error::{MeloError, MeloResult};
use crate::core::model::player::QueueItem;
use crate::domain::playlist::codec::ExportSongRecord;
use crate::domain::playlist::folder::FolderPlaylistSpec;

/// 静态歌单摘要。
#[derive(Debug, Clone)]
pub struct StaticPlaylistSummary {
    /// 歌单名称。
    pub name: String,
    /// 歌单内歌曲数量。
    pub count: usize,
}

/// 已持久化歌单摘要。
#[derive(Debug, Clone)]
pub struct StoredPlaylistSummary {
    /// 歌单名称。
    pub name: String,
    /// 歌单类型。
    pub kind: String,
    /// 歌单内歌曲数量。
    pub count: usize,
    /// 歌单累计总时长（秒）。
    pub total_duration_seconds: f64,
    /// 最近更新时间（RFC3339）。
    pub updated_at: Option<String>,
    /// 代表封面曲目 ID 列表（最多 4 个，按封面哈希/专辑去重）。
    pub cover_song_ids: Vec<i64>,
    /// 可选描述。
    pub description: Option<String>,
    /// 来源键（`folder` 歌单存 `FolderPlaylistSpec` JSON）。
    pub source_key: Option<String>,
    /// 自定义封面 Blob SHA-256（位于 `BlobStore`）。
    pub cover_blob_sha256: Option<String>,
}

/// 已持久化歌单记录。
#[derive(Debug, Clone)]
pub struct StoredPlaylist {
    /// 歌单 ID。
    pub id: i64,
    /// 歌单名称。
    pub name: String,
    /// 歌单类型。
    pub kind: String,
    /// 是否在常规列表中可见。
    pub visible: bool,
    /// 可选描述。
    pub description: Option<String>,
    /// 来源键（`folder` 歌单存 `FolderPlaylistSpec` JSON）。
    pub source_key: Option<String>,
    /// 自定义封面 Blob SHA-256（位于 `BlobStore`）。
    pub cover_blob_sha256: Option<String>,
}

/// smart 歌单物化 diff 结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmartSyncDiff {
    /// 新增成员数。
    pub added: usize,
    /// 移除成员数。
    pub removed: usize,
    /// 同步后总成员数。
    pub total: usize,
}

/// 歌单仓储（基于 `sqlx` SQLite）。
#[derive(Clone)]
pub struct PlaylistRepository {
    settings: Settings,
}

impl PlaylistRepository {
    /// 创建新的歌单仓储。
    pub fn new(settings: Settings) -> Self {
        Self { settings }
    }

    /// 创建静态歌单。
    pub async fn create_static(&self, name: &str, description: Option<&str>) -> MeloResult<()> {
        let pool = connect(&self.settings).await?;
        let existing =
            sqlx::query_scalar::<_, i64>("SELECT id FROM playlists WHERE name = ? LIMIT 1")
                .bind(name)
                .fetch_optional(&pool)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
        if existing.is_some() {
            return Err(MeloError::Message("playlist_conflict".to_string()));
        }

        let now = crate::core::db::now_text();
        sqlx::query(
            "INSERT INTO playlists
             (name, description, kind, source_kind, source_key, visible, expires_at, last_activated_at, created_at, updated_at)
             VALUES (?, ?, 'static', NULL, NULL, 1, NULL, NULL, ?, ?)",
        )
        .bind(name)
        .bind(description)
        .bind(&now)
        .bind(&now)
        .execute(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(())
    }

    /// 向静态歌单添加歌曲。
    pub async fn add_songs(&self, name: &str, song_ids: &[i64]) -> MeloResult<()> {
        let pool = connect(&self.settings).await?;
        let mut tx = pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|e| MeloError::Message(e.to_string()))?;
        let row = sqlx::query("SELECT id, kind FROM playlists WHERE name = ? LIMIT 1")
            .bind(name)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?
            .ok_or_else(|| MeloError::Message(format!("未找到歌单: {name}")))?;

        let playlist_id: i64 = row
            .try_get("id")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let kind: String = row
            .try_get("kind")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        if kind == "smart" {
            return Err(MeloError::Message("playlist_is_smart".to_string()));
        }
        if kind == "folder" {
            return Err(MeloError::Message("playlist_is_folder".to_string()));
        }

        Self::append_entries(&mut tx, playlist_id, song_ids).await?;
        tx.commit()
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(())
    }

    /// 删除静态歌单及其条目。
    pub async fn delete_static(&self, name: &str) -> MeloResult<u64> {
        let pool = connect(&self.settings).await?;
        let playlist_id = sqlx::query_scalar::<_, i64>(
            "SELECT id FROM playlists WHERE name = ? AND kind = 'static' LIMIT 1",
        )
        .bind(name)
        .fetch_optional(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?
        .ok_or_else(|| MeloError::Message("playlist_not_found".to_string()))?;

        let mut tx = pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        sqlx::query("DELETE FROM playlist_entries WHERE playlist_id = ?")
            .bind(playlist_id)
            .execute(&mut *tx)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let result = sqlx::query("DELETE FROM playlists WHERE id = ?")
            .bind(playlist_id)
            .execute(&mut *tx)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        tx.commit()
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(result.rows_affected())
    }

    /// 重命名静态歌单，新名称冲突时返回 `playlist_conflict`。
    pub async fn rename_static(&self, old: &str, new: &str) -> MeloResult<()> {
        if old == new {
            return Ok(());
        }

        let pool = connect(&self.settings).await?;
        let playlist_id = sqlx::query_scalar::<_, i64>(
            "SELECT id FROM playlists WHERE name = ? AND kind = 'static' LIMIT 1",
        )
        .bind(old)
        .fetch_optional(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?
        .ok_or_else(|| MeloError::Message("playlist_not_found".to_string()))?;

        let conflict =
            sqlx::query_scalar::<_, i64>("SELECT id FROM playlists WHERE name = ? LIMIT 1")
                .bind(new)
                .fetch_optional(&pool)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
        if conflict.is_some() {
            return Err(MeloError::Message("playlist_conflict".to_string()));
        }

        sqlx::query("UPDATE playlists SET name = ?, updated_at = ? WHERE id = ?")
            .bind(new)
            .bind(crate::core::db::now_text())
            .bind(playlist_id)
            .execute(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(())
    }

    /// 从静态歌单中移除指定歌曲并重排序号。
    pub async fn remove_songs(&self, name: &str, song_ids: &[i64]) -> MeloResult<u64> {
        if song_ids.is_empty() {
            return Ok(0);
        }

        let pool = connect(&self.settings).await?;
        let playlist_id = sqlx::query_scalar::<_, i64>(
            "SELECT id FROM playlists WHERE name = ? AND kind = 'static' LIMIT 1",
        )
        .bind(name)
        .fetch_optional(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?
        .ok_or_else(|| MeloError::Message("playlist_not_found".to_string()))?;

        let mut tx = pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        let mut qb =
            QueryBuilder::<sqlx::Sqlite>::new("DELETE FROM playlist_entries WHERE playlist_id = ");
        qb.push_bind(playlist_id);
        qb.push(" AND song_id IN (");
        let mut separated = qb.separated(", ");
        for id in song_ids {
            separated.push_bind(*id);
        }
        separated.push_unseparated(")");
        let deleted = qb
            .build()
            .execute(&mut *tx)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?
            .rows_affected();

        let remaining = sqlx::query(
            "SELECT id, position FROM playlist_entries WHERE playlist_id = ? ORDER BY position ASC",
        )
        .bind(playlist_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        for (index, row) in remaining.into_iter().enumerate() {
            let entry_id: i64 = row
                .try_get("id")
                .map_err(|err| MeloError::Message(err.to_string()))?;
            let position: i64 = row
                .try_get("position")
                .map_err(|err| MeloError::Message(err.to_string()))?;
            if position == index as i64 {
                continue;
            }
            sqlx::query("UPDATE playlist_entries SET position = ? WHERE id = ?")
                .bind(index as i64)
                .bind(entry_id)
                .execute(&mut *tx)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
        }

        tx.commit()
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(deleted)
    }

    /// 按名称查找已持久化歌单。
    pub async fn find_by_name(&self, name: &str) -> MeloResult<Option<StoredPlaylist>> {
        let pool = connect(&self.settings).await?;
        let row = sqlx::query(
            "SELECT id, name, kind, visible, description, source_key, cover_blob_sha256 FROM playlists WHERE name = ? LIMIT 1",
        )
        .bind(name)
        .fetch_optional(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        row.map(|row| {
            Ok(StoredPlaylist {
                id: row.try_get("id")?,
                name: row.try_get("name")?,
                kind: row.try_get("kind")?,
                visible: row.try_get("visible")?,
                description: row.try_get("description")?,
                source_key: row.try_get("source_key")?,
                cover_blob_sha256: row.try_get("cover_blob_sha256")?,
            })
        })
        .transpose()
        .map_err(|err: sqlx::Error| MeloError::Message(err.to_string()))
    }

    /// 设置或清空指定歌单的自定义封面 Blob 引用（返回更新前的旧 SHA-256）。
    pub async fn set_cover_blob(
        &self,
        name: &str,
        cover_blob_sha256: Option<&str>,
    ) -> MeloResult<Option<String>> {
        let pool = connect(&self.settings).await?;
        let existing =
            sqlx::query("SELECT id, cover_blob_sha256 FROM playlists WHERE name = ? LIMIT 1")
                .bind(name)
                .fetch_optional(&pool)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?
                .ok_or_else(|| MeloError::Message("playlist_not_found".to_string()))?;
        let playlist_id: i64 = existing
            .try_get("id")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let prev_sha: Option<String> = existing
            .try_get("cover_blob_sha256")
            .map_err(|err| MeloError::Message(err.to_string()))?;

        sqlx::query("UPDATE playlists SET cover_blob_sha256 = ?, updated_at = ? WHERE id = ?")
            .bind(cover_blob_sha256)
            .bind(crate::core::db::now_text())
            .bind(playlist_id)
            .execute(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(prev_sha)
    }

    /// 列出静态歌单摘要。
    pub async fn list_static(&self) -> MeloResult<Vec<StaticPlaylistSummary>> {
        let pool = connect(&self.settings).await?;
        let rows = sqlx::query(
            "SELECT playlists.name AS name, COUNT(playlist_entries.id) AS count
             FROM playlists
             LEFT JOIN playlist_entries ON playlist_entries.playlist_id = playlists.id
             WHERE playlists.kind = 'static'
             GROUP BY playlists.id
             ORDER BY playlists.name ASC",
        )
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        rows.into_iter()
            .map(|row| {
                Ok(StaticPlaylistSummary {
                    name: row.try_get("name")?,
                    count: row.try_get::<i64, _>("count")? as usize,
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()
            .map_err(|err| MeloError::Message(err.to_string()))
    }

    /// 列出所有可见的已持久化歌单摘要。
    pub async fn list_visible(&self) -> MeloResult<Vec<StoredPlaylistSummary>> {
        let pool = connect(&self.settings).await?;
        let rows = sqlx::query(
            "SELECT playlists.id AS id, playlists.name AS name, playlists.kind AS kind,
                    playlists.description AS description, playlists.source_key AS source_key,
                    playlists.cover_blob_sha256 AS cover_blob_sha256,
                    playlists.updated_at AS updated_at,
                    COUNT(playlist_entries.id) AS count,
                    COALESCE(SUM(songs.duration_seconds), 0.0) AS total_duration_seconds
             FROM playlists
             LEFT JOIN playlist_entries ON playlist_entries.playlist_id = playlists.id
             LEFT JOIN songs ON songs.id = playlist_entries.song_id
             WHERE playlists.visible = 1
             GROUP BY playlists.id
             ORDER BY playlists.name ASC",
        )
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        // 一次批量查询全部可见非文件夹歌单的带封面曲目，按封面内容哈希/专辑去重挑出最多 4 张代表封面。
        let cover_rows = sqlx::query(
            "SELECT p.id AS playlist_id, s.id AS song_id,
                    COALESCE(
                        NULLIF(ar.hash, ''),
                        CASE WHEN s.album_id IS NOT NULL THEN 'album:' || s.album_id ELSE 'song:' || s.id END
                    ) AS cover_key
             FROM playlists p
             JOIN playlist_entries e ON e.playlist_id = p.id
             JOIN songs s ON s.id = e.song_id
             JOIN artwork_refs ar ON ar.owner_kind = 'song' AND ar.owner_id = s.id
             WHERE p.visible = 1 AND p.kind != 'folder'
             ORDER BY p.id ASC, e.position ASC, e.id ASC",
        )
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        let mut covers_by_playlist: HashMap<i64, Vec<i64>> = HashMap::new();
        let mut seen_keys_by_playlist: HashMap<i64, HashSet<String>> = HashMap::new();
        for crow in cover_rows {
            let pid: i64 = crow
                .try_get("playlist_id")
                .map_err(|err| MeloError::Message(err.to_string()))?;
            let list = covers_by_playlist.entry(pid).or_default();
            if list.len() >= 4 {
                continue;
            }
            let song_id: i64 = crow
                .try_get("song_id")
                .map_err(|err| MeloError::Message(err.to_string()))?;
            let key: String = crow
                .try_get("cover_key")
                .map_err(|err| MeloError::Message(err.to_string()))?;
            if seen_keys_by_playlist.entry(pid).or_default().insert(key) {
                list.push(song_id);
            }
        }

        rows.into_iter()
            .map(|row| {
                let id: i64 = row.try_get("id")?;
                Ok(StoredPlaylistSummary {
                    name: row.try_get("name")?,
                    kind: row.try_get("kind")?,
                    count: row.try_get::<i64, _>("count")? as usize,
                    total_duration_seconds: row
                        .try_get::<f64, _>("total_duration_seconds")
                        .unwrap_or(0.0),
                    updated_at: row.try_get("updated_at")?,
                    cover_song_ids: covers_by_playlist.remove(&id).unwrap_or_default(),
                    description: row.try_get("description")?,
                    source_key: row.try_get("source_key")?,
                    cover_blob_sha256: row.try_get("cover_blob_sha256")?,
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()
            .map_err(|err| MeloError::Message(err.to_string()))
    }

    /// 在同一写事务里取下一位置，避免并发附加和级联删除后的位置冲突。
    async fn append_entries(
        conn: &mut sqlx::SqliteConnection,
        playlist_id: i64,
        song_ids: &[i64],
    ) -> MeloResult<()> {
        let mut position = sqlx::query_scalar::<_, i64>(
            "SELECT COALESCE(MAX(position)+1,0) FROM playlist_entries WHERE playlist_id = ?",
        )
        .bind(playlist_id)
        .fetch_one(&mut *conn)
        .await
        .map_err(|e| MeloError::Message(e.to_string()))?;
        let now = crate::core::db::now_text();
        for chunk in song_ids.chunks(200) {
            let mut query = QueryBuilder::<sqlx::Sqlite>::new(
                "INSERT INTO playlist_entries (playlist_id,song_id,position,added_at) ",
            );
            query.push_values(chunk, |mut row, id| {
                row.push_bind(playlist_id)
                    .push_bind(*id)
                    .push_bind(position)
                    .push_bind(&now);
                position += 1;
            });
            query
                .build()
                .execute(&mut *conn)
                .await
                .map_err(|e| MeloError::Message(e.to_string()))?;
        }
        Ok(())
    }

    /// 只追加仍属于临时歌单的任务结果，禁止触及已转成静态的歌单。
    pub(crate) async fn append_ephemeral(
        &self,
        playlist_id: i64,
        song_ids: &[i64],
    ) -> MeloResult<()> {
        let pool = connect(&self.settings).await?;
        let mut tx = pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|e| MeloError::Message(e.to_string()))?;
        let result =
            sqlx::query("UPDATE playlists SET updated_at = ? WHERE id = ? AND kind = 'ephemeral'")
                .bind(crate::core::db::now_text())
                .bind(playlist_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| MeloError::Message(e.to_string()))?;
        if result.rows_affected() != 1 {
            return Err(MeloError::Message("playlist_not_found".into()));
        }
        Self::append_entries(&mut tx, playlist_id, song_ids).await?;
        tx.commit()
            .await
            .map_err(|e| MeloError::Message(e.to_string()))
    }

    /// 从歌单成员直接生成有序队列，不经过带歌词的预览模型。
    pub(crate) async fn queue_items(&self, name: &str) -> MeloResult<Vec<QueueItem>> {
        let pool = connect(&self.settings).await?;
        let rows = sqlx::query_as::<_, (i64, String, String, Option<f64>)>(
            "SELECT s.id, s.path, s.title, s.duration_seconds FROM playlists p
             JOIN playlist_entries e ON e.playlist_id=p.id JOIN songs s ON s.id=e.song_id
             WHERE p.name=? ORDER BY e.position, e.id",
        )
        .bind(name)
        .fetch_all(&pool)
        .await
        .map_err(|e| MeloError::Message(e.to_string()))?;
        Ok(rows
            .into_iter()
            .map(|(song_id, path, title, duration_seconds)| QueueItem {
                song_id,
                path,
                title,
                duration_seconds,
            })
            .collect())
    }

    /// 复用或创建临时歌单，并在单个事务中重建其成员关系。
    pub async fn upsert_ephemeral(
        &self,
        name: &str,
        source_kind: &str,
        source_key: &str,
        visible: bool,
        expires_at: Option<&str>,
        song_ids: &[i64],
    ) -> MeloResult<StoredPlaylist> {
        let pool = connect(&self.settings).await?;
        let mut tx = pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let now = crate::core::db::now_text();

        let existing_id = sqlx::query_scalar::<_, i64>(
            "SELECT id FROM playlists
             WHERE kind = 'ephemeral' AND source_kind = ? AND source_key = ?
             LIMIT 1",
        )
        .bind(source_kind)
        .bind(source_key)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        let playlist_id = if let Some(playlist_id) = existing_id {
            sqlx::query(
                "UPDATE playlists
                 SET name = ?, description = NULL, visible = ?, expires_at = ?,
                     last_activated_at = ?, updated_at = ?
                 WHERE id = ?",
            )
            .bind(name)
            .bind(visible)
            .bind(expires_at)
            .bind(&now)
            .bind(&now)
            .bind(playlist_id)
            .execute(&mut *tx)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

            sqlx::query("DELETE FROM playlist_entries WHERE playlist_id = ?")
                .bind(playlist_id)
                .execute(&mut *tx)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
            playlist_id
        } else {
            sqlx::query(
                "INSERT INTO playlists
                 (name, description, kind, source_kind, source_key, visible, expires_at, last_activated_at, created_at, updated_at)
                 VALUES (?, NULL, 'ephemeral', ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(name)
            .bind(source_kind)
            .bind(source_key)
            .bind(visible)
            .bind(expires_at)
            .bind(&now)
            .bind(&now)
            .bind(&now)
            .execute(&mut *tx)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?
            .last_insert_rowid()
        };

        Self::append_entries(&mut tx, playlist_id, song_ids).await?;
        tx.commit()
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        Ok(StoredPlaylist {
            id: playlist_id,
            name: name.to_string(),
            kind: "ephemeral".to_string(),
            visible,
            description: None,
            source_key: Some(source_key.to_string()),
            cover_blob_sha256: None,
        })
    }

    /// 将临时歌单提升为正式静态歌单。
    pub async fn promote_ephemeral(&self, source_key: &str, new_name: &str) -> MeloResult<()> {
        let pool = connect(&self.settings).await?;
        let playlist_id = sqlx::query_scalar::<_, i64>(
            "SELECT id FROM playlists WHERE kind = 'ephemeral' AND source_key = ? LIMIT 1",
        )
        .bind(source_key)
        .fetch_optional(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?
        .ok_or_else(|| MeloError::Message(format!("未找到临时歌单: {source_key}")))?;

        sqlx::query(
            "UPDATE playlists
             SET name = ?, kind = 'static', source_kind = NULL, source_key = NULL,
                 visible = 1, expires_at = NULL, last_activated_at = NULL, updated_at = ?
             WHERE id = ?",
        )
        .bind(new_name)
        .bind(crate::core::db::now_text())
        .bind(playlist_id)
        .execute(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(())
    }

    /// 清理已经过期的临时歌单。
    pub async fn cleanup_expired(&self, now_text: &str) -> MeloResult<u64> {
        let pool = connect(&self.settings).await?;
        let result = sqlx::query(
            "DELETE FROM playlists
             WHERE kind = 'ephemeral' AND expires_at IS NOT NULL AND expires_at <= ?",
        )
        .bind(now_text)
        .execute(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(result.rows_affected())
    }

    /// 预览静态歌单中的歌曲。
    pub async fn preview_static(
        &self,
        name: &str,
    ) -> MeloResult<Vec<crate::domain::library::repository::SongRecord>> {
        let pool = connect(&self.settings).await?;
        let rows = sqlx::query(
            "SELECT songs.id, songs.title, songs.lyrics, songs.lyrics_source_kind,
                    songs.duration_seconds, artists.name AS artist, albums.title AS album,
                    songs.is_favorite, songs.rating, songs.added_at, songs.file_mtime,
                    songs.relative_path
             FROM playlists
             JOIN playlist_entries ON playlist_entries.playlist_id = playlists.id
             JOIN songs ON songs.id = playlist_entries.song_id
             LEFT JOIN artists ON artists.id = songs.artist_id
             LEFT JOIN albums ON albums.id = songs.album_id
             WHERE playlists.name = ?
             ORDER BY playlist_entries.position ASC",
        )
        .bind(name)
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        rows.into_iter()
            .map(|row| {
                Ok(crate::domain::library::repository::SongRecord {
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

    /// 将 smart 歌单成员物化到 DB（kind=smart），返回 diff 统计。
    pub async fn materialize_smart_members(
        &self,
        name: &str,
        song_ids: &[i64],
    ) -> MeloResult<SmartSyncDiff> {
        let pool = connect(&self.settings).await?;
        let mut tx = pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let now = crate::core::db::now_text();

        let existing = sqlx::query("SELECT id, kind FROM playlists WHERE name = ? LIMIT 1")
            .bind(name)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        let playlist_id = match existing {
            Some(row) => {
                let kind: String = row
                    .try_get("kind")
                    .map_err(|err| MeloError::Message(err.to_string()))?;
                if kind != "smart" {
                    return Err(MeloError::Message("playlist_conflict".to_string()));
                }
                let id: i64 = row
                    .try_get("id")
                    .map_err(|err| MeloError::Message(err.to_string()))?;
                sqlx::query("UPDATE playlists SET updated_at = ? WHERE id = ?")
                    .bind(&now)
                    .bind(id)
                    .execute(&mut *tx)
                    .await
                    .map_err(|err| MeloError::Message(err.to_string()))?;
                id
            }
            None => sqlx::query(
                "INSERT INTO playlists
                 (name, description, kind, source_kind, source_key, visible, expires_at, last_activated_at, created_at, updated_at)
                 VALUES (?, 'smart', 'smart', 'smart', ?, 1, NULL, NULL, ?, ?)",
            )
            .bind(name)
            .bind(name)
            .bind(&now)
            .bind(&now)
            .execute(&mut *tx)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?
            .last_insert_rowid(),
        };

        let current_ids: HashSet<i64> = sqlx::query_scalar::<_, i64>(
            "SELECT song_id FROM playlist_entries WHERE playlist_id = ?",
        )
        .bind(playlist_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?
        .into_iter()
        .collect();
        let target_ids: HashSet<i64> = song_ids.iter().copied().collect();

        let removed = current_ids.difference(&target_ids).count();
        let added = target_ids.difference(&current_ids).count();

        sqlx::query("DELETE FROM playlist_entries WHERE playlist_id = ?")
            .bind(playlist_id)
            .execute(&mut *tx)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        Self::append_entries(&mut tx, playlist_id, song_ids).await?;
        tx.commit()
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        Ok(SmartSyncDiff {
            added,
            removed,
            total: song_ids.len(),
        })
    }

    /// 读取已物化歌单的成员 song_id（按 position）。
    pub async fn list_entry_song_ids(&self, name: &str) -> MeloResult<Vec<i64>> {
        let pool = connect(&self.settings).await?;
        let Some(playlist_id) =
            sqlx::query_scalar::<_, i64>("SELECT id FROM playlists WHERE name = ? LIMIT 1")
                .bind(name)
                .fetch_optional(&pool)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?
        else {
            return Ok(Vec::new());
        };

        sqlx::query_scalar::<_, i64>(
            "SELECT song_id FROM playlist_entries WHERE playlist_id = ? ORDER BY position ASC",
        )
        .bind(playlist_id)
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))
    }

    /// 创建绑定曲库目录的动态文件夹歌单（`kind = 'folder'`）。
    ///
    /// # 参数
    /// - `name`：歌单名
    /// - `description`：可选描述
    /// - `spec`：目录与递归策略定义
    ///
    /// # 返回值
    /// - `MeloResult<()>`：写入结果（重名返回 `playlist_conflict`）
    pub async fn create_folder(
        &self,
        name: &str,
        description: Option<&str>,
        spec: &FolderPlaylistSpec,
    ) -> MeloResult<()> {
        let pool = connect(&self.settings).await?;
        let existing =
            sqlx::query_scalar::<_, i64>("SELECT id FROM playlists WHERE name = ? LIMIT 1")
                .bind(name)
                .fetch_optional(&pool)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
        if existing.is_some() {
            return Err(MeloError::Message("playlist_conflict".to_string()));
        }

        let spec_json =
            serde_json::to_string(spec).map_err(|err| MeloError::Message(err.to_string()))?;
        let now = crate::core::db::now_text();
        sqlx::query(
            "INSERT INTO playlists
             (name, description, kind, source_kind, source_key, visible, expires_at, last_activated_at, created_at, updated_at)
             VALUES (?, ?, 'folder', 'folder', ?, 1, NULL, NULL, ?, ?)",
        )
        .bind(name)
        .bind(description)
        .bind(&spec_json)
        .bind(&now)
        .bind(&now)
        .execute(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(())
    }

    /// 更新已有文件夹动态歌单的规则（如切换 `recursive` 开关）。
    ///
    /// # 参数
    /// - `name`：歌单名
    /// - `spec`：新的目录规则
    ///
    /// # 返回值
    /// - `MeloResult<()>`：更新结果
    pub async fn update_folder_spec(
        &self,
        name: &str,
        spec: &FolderPlaylistSpec,
    ) -> MeloResult<()> {
        let pool = connect(&self.settings).await?;
        let row = sqlx::query("SELECT id, kind FROM playlists WHERE name = ? LIMIT 1")
            .bind(name)
            .fetch_optional(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?
            .ok_or_else(|| MeloError::Message("playlist_not_found".to_string()))?;
        let kind: String = row
            .try_get("kind")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        if kind != "folder" {
            return Err(MeloError::Message("playlist_not_folder".to_string()));
        }
        let id: i64 = row
            .try_get("id")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let spec_json =
            serde_json::to_string(spec).map_err(|err| MeloError::Message(err.to_string()))?;
        sqlx::query("UPDATE playlists SET source_key = ?, updated_at = ? WHERE id = ?")
            .bind(&spec_json)
            .bind(crate::core::db::now_text())
            .bind(id)
            .execute(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(())
    }

    /// 删除静态、文件夹动态或 SQLite 智能歌单，并返回 `(影响行数, 原类型)`。
    pub async fn delete_static_or_folder(&self, name: &str) -> MeloResult<(u64, String)> {
        let pool = connect(&self.settings).await?;
        let row = sqlx::query(
            "SELECT id, kind FROM playlists
             WHERE name = ?
               AND (kind IN ('static', 'folder') OR (kind = 'smart' AND source_kind = 'smart_query'))
             LIMIT 1",
        )
        .bind(name)
        .fetch_optional(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?
        .ok_or_else(|| MeloError::Message("playlist_not_found".to_string()))?;

        let playlist_id: i64 = row
            .try_get("id")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let kind: String = row
            .try_get("kind")
            .map_err(|err| MeloError::Message(err.to_string()))?;

        let mut tx = pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        sqlx::query("DELETE FROM playlist_entries WHERE playlist_id = ?")
            .bind(playlist_id)
            .execute(&mut *tx)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let result = sqlx::query("DELETE FROM playlists WHERE id = ?")
            .bind(playlist_id)
            .execute(&mut *tx)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        tx.commit()
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok((result.rows_affected(), kind))
    }

    /// 重命名静态、文件夹动态或 SQLite 智能歌单，并返回歌单类型。
    pub async fn rename_static_or_folder(&self, old: &str, new: &str) -> MeloResult<String> {
        let pool = connect(&self.settings).await?;
        let row = sqlx::query(
            "SELECT id, kind FROM playlists
             WHERE name = ?
               AND (kind IN ('static', 'folder') OR (kind = 'smart' AND source_kind = 'smart_query'))
             LIMIT 1",
        )
        .bind(old)
        .fetch_optional(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?
        .ok_or_else(|| MeloError::Message("playlist_not_found".to_string()))?;

        let playlist_id: i64 = row
            .try_get("id")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let kind: String = row
            .try_get("kind")
            .map_err(|err| MeloError::Message(err.to_string()))?;

        if old == new {
            return Ok(kind);
        }

        let conflict =
            sqlx::query_scalar::<_, i64>("SELECT id FROM playlists WHERE name = ? LIMIT 1")
                .bind(new)
                .fetch_optional(&pool)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
        if conflict.is_some() {
            return Err(MeloError::Message("playlist_conflict".to_string()));
        }

        sqlx::query("UPDATE playlists SET name = ?, updated_at = ? WHERE id = ?")
            .bind(new)
            .bind(crate::core::db::now_text())
            .bind(playlist_id)
            .execute(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(kind)
    }

    /// 列出全部已固定的文件夹动态歌单 `(name, description, FolderPlaylistSpec)`。
    pub async fn list_folder_specs(
        &self,
    ) -> MeloResult<Vec<(String, Option<String>, FolderPlaylistSpec)>> {
        let pool = connect(&self.settings).await?;
        let rows = sqlx::query(
            "SELECT name, description, source_key FROM playlists WHERE kind = 'folder' ORDER BY name ASC",
        )
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let name: String = row
                .try_get("name")
                .map_err(|err| MeloError::Message(err.to_string()))?;
            let description: Option<String> = row
                .try_get("description")
                .map_err(|err| MeloError::Message(err.to_string()))?;
            let raw_key: Option<String> = row
                .try_get("source_key")
                .map_err(|err| MeloError::Message(err.to_string()))?;
            if let Some(key) = raw_key
                && let Ok(spec) = serde_json::from_str::<FolderPlaylistSpec>(&key)
            {
                out.push((name, description, spec));
            }
        }
        Ok(out)
    }

    /// 创建或更新持久化于 SQLite 的动态智能歌单（`kind='smart', source_kind='smart_query'`）。
    ///
    /// # 参数
    /// - `name`：歌单名
    /// - `query`：已校验合法的 `SmartQuery` 表达式
    /// - `description`：可选描述
    ///
    /// # 返回值
    /// - `MeloResult<()>`：写入结果；若存在同名非智能歌单返回 `playlist_conflict`
    pub async fn upsert_smart_playlist(
        &self,
        name: &str,
        query: &str,
        description: Option<&str>,
    ) -> MeloResult<()> {
        let pool = connect(&self.settings).await?;
        let now = crate::core::db::now_text();
        let existing =
            sqlx::query("SELECT id, kind, source_kind FROM playlists WHERE name = ? LIMIT 1")
                .bind(name)
                .fetch_optional(&pool)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;

        match existing {
            Some(row) => {
                let id: i64 = row
                    .try_get("id")
                    .map_err(|err| MeloError::Message(err.to_string()))?;
                let kind: String = row
                    .try_get("kind")
                    .map_err(|err| MeloError::Message(err.to_string()))?;
                let source_kind: Option<String> = row
                    .try_get("source_kind")
                    .map_err(|err| MeloError::Message(err.to_string()))?;
                if kind != "smart" || source_kind.as_deref() != Some("smart_query") {
                    return Err(MeloError::Message("playlist_conflict".to_string()));
                }
                sqlx::query(
                    "UPDATE playlists
                     SET source_key = ?, description = COALESCE(?, description), visible = 1, updated_at = ?
                     WHERE id = ?",
                )
                .bind(query)
                .bind(description)
                .bind(&now)
                .bind(id)
                .execute(&pool)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
            }
            None => {
                sqlx::query(
                    "INSERT INTO playlists
                     (name, description, kind, source_kind, source_key, visible, expires_at, last_activated_at, created_at, updated_at)
                     VALUES (?, ?, 'smart', 'smart_query', ?, 1, NULL, NULL, ?, ?)",
                )
                .bind(name)
                .bind(description)
                .bind(query)
                .bind(&now)
                .bind(&now)
                .execute(&pool)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
            }
        }
        Ok(())
    }

    /// 列出所有持久化于 SQLite 的动态智能歌单（`(name, query, description, updated_at, cover_blob_sha256)`）。
    pub async fn list_db_smart_playlists(
        &self,
    ) -> MeloResult<
        Vec<(
            String,
            String,
            Option<String>,
            Option<String>,
            Option<String>,
        )>,
    > {
        let pool = connect(&self.settings).await?;
        let rows = sqlx::query(
            "SELECT name, source_key, description, updated_at, cover_blob_sha256
             FROM playlists
             WHERE kind = 'smart' AND source_kind = 'smart_query' AND visible = 1
             ORDER BY name ASC",
        )
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let name: String = row
                .try_get("name")
                .map_err(|err| MeloError::Message(err.to_string()))?;
            let query: Option<String> = row
                .try_get("source_key")
                .map_err(|err| MeloError::Message(err.to_string()))?;
            let Some(query) = query.filter(|q| !q.trim().is_empty()) else {
                continue;
            };
            let description: Option<String> = row
                .try_get("description")
                .map_err(|err| MeloError::Message(err.to_string()))?;
            let updated_at: Option<String> = row
                .try_get("updated_at")
                .map_err(|err| MeloError::Message(err.to_string()))?;
            let cover_blob_sha256: Option<String> = row
                .try_get("cover_blob_sha256")
                .map_err(|err| MeloError::Message(err.to_string()))?;
            out.push((name, query, description, updated_at, cover_blob_sha256));
        }
        Ok(out)
    }

    /// 按名称查找持久化于 SQLite 的动态智能歌单规则（`(query, description)`）。
    pub async fn find_db_smart_query(
        &self,
        name: &str,
    ) -> MeloResult<Option<(String, Option<String>)>> {
        let pool = connect(&self.settings).await?;
        let row = sqlx::query(
            "SELECT source_key, description
             FROM playlists
             WHERE name = ? AND kind = 'smart' AND source_kind = 'smart_query'
             LIMIT 1",
        )
        .bind(name)
        .fetch_optional(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        match row {
            Some(row) => {
                let query: Option<String> = row
                    .try_get("source_key")
                    .map_err(|err| MeloError::Message(err.to_string()))?;
                let description: Option<String> = row
                    .try_get("description")
                    .map_err(|err| MeloError::Message(err.to_string()))?;
                Ok(query.map(|q| (q, description)))
            }
            None => Ok(None),
        }
    }

    /// 在单事务内新建或覆盖静态歌单的全部成员（供导入提交与文件夹快照使用）。
    ///
    /// # 参数
    /// - `name`：目标静态歌单名
    /// - `description`：可选描述
    /// - `song_ids`：按顺序写入的歌曲 ID 列表
    /// - `overwrite_existing`：`true` 允许覆盖已有静态歌单；`false` 遇重名返回 `playlist_conflict`
    ///
    /// # 返回值
    /// - `MeloResult<()>`：写入结果
    pub async fn upsert_static_entries(
        &self,
        name: &str,
        description: Option<&str>,
        song_ids: &[i64],
        overwrite_existing: bool,
    ) -> MeloResult<()> {
        let pool = connect(&self.settings).await?;
        let mut tx = pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let now = crate::core::db::now_text();

        let existing = sqlx::query("SELECT id, kind FROM playlists WHERE name = ? LIMIT 1")
            .bind(name)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        let playlist_id = match existing {
            Some(row) => {
                if !overwrite_existing {
                    return Err(MeloError::Message("playlist_conflict".to_string()));
                }
                let kind: String = row
                    .try_get("kind")
                    .map_err(|err| MeloError::Message(err.to_string()))?;
                if kind != "static" {
                    return Err(MeloError::Message("playlist_conflict".to_string()));
                }
                let id: i64 = row
                    .try_get("id")
                    .map_err(|err| MeloError::Message(err.to_string()))?;
                sqlx::query("UPDATE playlists SET description = ?, updated_at = ? WHERE id = ?")
                    .bind(description)
                    .bind(&now)
                    .bind(id)
                    .execute(&mut *tx)
                    .await
                    .map_err(|err| MeloError::Message(err.to_string()))?;
                sqlx::query("DELETE FROM playlist_entries WHERE playlist_id = ?")
                    .bind(id)
                    .execute(&mut *tx)
                    .await
                    .map_err(|err| MeloError::Message(err.to_string()))?;
                id
            }
            None => sqlx::query(
                "INSERT INTO playlists
                 (name, description, kind, source_kind, source_key, visible, expires_at, last_activated_at, created_at, updated_at)
                 VALUES (?, ?, 'static', NULL, NULL, 1, NULL, NULL, ?, ?)",
            )
            .bind(name)
            .bind(description)
            .bind(&now)
            .bind(&now)
            .execute(&mut *tx)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?
            .last_insert_rowid(),
        };

        if !song_ids.is_empty() {
            Self::append_entries(&mut tx, playlist_id, song_ids).await?;
        }
        tx.commit()
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(())
    }

    /// 按指定顺序的 `song_ids` 批量读取完整导出字段（用于 5 种歌单格式导出）。
    pub async fn export_songs_by_ids(&self, song_ids: &[i64]) -> MeloResult<Vec<ExportSongRecord>> {
        if song_ids.is_empty() {
            return Ok(Vec::new());
        }
        let pool = connect(&self.settings).await?;
        let mut by_id: HashMap<i64, ExportSongRecord> = HashMap::with_capacity(song_ids.len());
        for chunk in song_ids.chunks(200) {
            let mut qb = QueryBuilder::<sqlx::Sqlite>::new(
                "SELECT s.id, s.title, a.name AS artist, al.title AS album,
                        s.duration_seconds, s.path, s.relative_path, s.audio_hash,
                        s.is_favorite, s.rating
                 FROM songs s
                 LEFT JOIN artists a ON a.id = s.artist_id
                 LEFT JOIN albums al ON al.id = s.album_id
                 WHERE s.id IN (",
            );
            let mut separated = qb.separated(", ");
            for id in chunk {
                separated.push_bind(*id);
            }
            separated.push_unseparated(")");
            let rows = qb
                .build()
                .fetch_all(&pool)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
            for row in rows {
                let id: i64 = row
                    .try_get("id")
                    .map_err(|err| MeloError::Message(err.to_string()))?;
                by_id.insert(
                    id,
                    ExportSongRecord {
                        id,
                        title: row
                            .try_get("title")
                            .map_err(|err| MeloError::Message(err.to_string()))?,
                        artist: row
                            .try_get("artist")
                            .map_err(|err| MeloError::Message(err.to_string()))?,
                        album: row
                            .try_get("album")
                            .map_err(|err| MeloError::Message(err.to_string()))?,
                        duration_seconds: row
                            .try_get("duration_seconds")
                            .map_err(|err| MeloError::Message(err.to_string()))?,
                        path: row
                            .try_get("path")
                            .map_err(|err| MeloError::Message(err.to_string()))?,
                        relative_path: row
                            .try_get("relative_path")
                            .map_err(|err| MeloError::Message(err.to_string()))?,
                        audio_hash: row
                            .try_get("audio_hash")
                            .map_err(|err| MeloError::Message(err.to_string()))?,
                        is_favorite: row
                            .try_get::<i64, _>("is_favorite")
                            .map_err(|err| MeloError::Message(err.to_string()))?
                            != 0,
                        rating: u8::try_from(
                            row.try_get::<i64, _>("rating")
                                .map_err(|err| MeloError::Message(err.to_string()))?,
                        )
                        .unwrap_or(0),
                    },
                );
            }
        }
        Ok(song_ids
            .iter()
            .filter_map(|id| by_id.get(id).cloned())
            .collect())
    }
}

#[async_trait]
impl PlaylistStore for PlaylistRepository {
    async fn create_static(&self, name: &str, description: Option<&str>) -> MeloResult<()> {
        Self::create_static(self, name, description).await
    }

    async fn add_songs(&self, name: &str, song_ids: &[i64]) -> MeloResult<()> {
        Self::add_songs(self, name, song_ids).await
    }

    async fn delete_static(&self, name: &str) -> MeloResult<u64> {
        Self::delete_static(self, name).await
    }

    async fn rename_static(&self, old: &str, new: &str) -> MeloResult<()> {
        Self::rename_static(self, old, new).await
    }

    async fn remove_songs(&self, name: &str, song_ids: &[i64]) -> MeloResult<u64> {
        Self::remove_songs(self, name, song_ids).await
    }

    async fn find_by_name(&self, name: &str) -> MeloResult<Option<StoredPlaylist>> {
        Self::find_by_name(self, name).await
    }

    async fn list_static(&self) -> MeloResult<Vec<StaticPlaylistSummary>> {
        Self::list_static(self).await
    }

    async fn list_visible(&self) -> MeloResult<Vec<StoredPlaylistSummary>> {
        Self::list_visible(self).await
    }

    async fn preview_static(
        &self,
        name: &str,
    ) -> MeloResult<Vec<crate::domain::library::repository::SongRecord>> {
        Self::preview_static(self, name).await
    }

    async fn materialize_smart_members(
        &self,
        name: &str,
        song_ids: &[i64],
    ) -> MeloResult<SmartSyncDiff> {
        Self::materialize_smart_members(self, name, song_ids).await
    }
}
