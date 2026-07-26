use sea_orm::ActiveValue::Set;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseBackend, EntityTrait, IntoActiveModel,
    PaginatorTrait, QueryFilter, Statement, TransactionTrait,
};

use crate::core::config::settings::Settings;
use crate::core::db::connection::connect;
use crate::core::db::entities::{playlist_entries, playlists};
use crate::core::error::{MeloError, MeloResult};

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

/// 静态歌单仓储。
#[derive(Clone)]
pub struct PlaylistRepository {
    settings: Settings,
}

impl PlaylistRepository {
    /// 创建新的静态歌单仓储。
    ///
    /// # 参数
    /// - `settings`：全局配置
    ///
    /// # 返回值
    /// - `Self`：仓储对象
    pub fn new(settings: Settings) -> Self {
        Self { settings }
    }

    /// 创建静态歌单。
    ///
    /// # 参数
    /// - `name`：歌单名
    /// - `description`：可选描述
    ///
    /// # 返回值
    /// - `MeloResult<()>`：创建结果
    pub async fn create_static(&self, name: &str, description: Option<&str>) -> MeloResult<()> {
        let connection = connect(&self.settings).await?;
        let existing = playlists::Entity::find()
            .filter(playlists::Column::Name.eq(name))
            .one(&connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        if existing.is_some() {
            return Err(MeloError::Message("playlist_conflict".to_string()));
        }

        let now = crate::core::db::now_text();
        playlists::ActiveModel {
            name: Set(name.to_string()),
            description: Set(description.map(ToString::to_string)),
            kind: Set("static".to_string()),
            source_kind: Set(None),
            source_key: Set(None),
            visible: Set(true),
            expires_at: Set(None),
            last_activated_at: Set(None),
            created_at: Set(now.clone()),
            updated_at: Set(now),
            ..Default::default()
        }
        .insert(&connection)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(())
    }

    /// 向静态歌单添加歌曲。
    ///
    /// # 参数
    /// - `name`：歌单名
    /// - `song_ids`：歌曲 ID 列表
    ///
    /// # 返回值
    /// - `MeloResult<()>`：写入结果
    pub async fn add_songs(&self, name: &str, song_ids: &[i64]) -> MeloResult<()> {
        let connection = connect(&self.settings).await?;
        let playlist = playlists::Entity::find()
            .filter(playlists::Column::Name.eq(name))
            .one(&connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?
            .ok_or_else(|| MeloError::Message(format!("未找到歌单: {name}")))?;
        if playlist.kind == "smart" {
            return Err(MeloError::Message("playlist_is_smart".to_string()));
        }

        let current_count = playlist_entries::Entity::find()
            .filter(playlist_entries::Column::PlaylistId.eq(playlist.id))
            .count(&connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))? as i64;
        let now = crate::core::db::now_text();

        for (offset, song_id) in song_ids.iter().enumerate() {
            playlist_entries::ActiveModel {
                playlist_id: Set(playlist.id),
                song_id: Set(*song_id),
                position: Set(current_count + offset as i64),
                added_at: Set(now.clone()),
                ..Default::default()
            }
            .insert(&connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        }

        Ok(())
    }

    /// 删除静态歌单及其条目。
    ///
    /// # 参数
    /// - `name`：歌单名
    ///
    /// # 返回值
    /// - `MeloResult<u64>`：删除的歌单行数
    pub async fn delete_static(&self, name: &str) -> MeloResult<u64> {
        let connection = connect(&self.settings).await?;
        let playlist = playlists::Entity::find()
            .filter(playlists::Column::Name.eq(name))
            .filter(playlists::Column::Kind.eq("static"))
            .one(&connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?
            .ok_or_else(|| MeloError::Message("playlist_not_found".to_string()))?;

        // entries 有 cascade，但显式删除可避免不同后端差异。
        playlist_entries::Entity::delete_many()
            .filter(playlist_entries::Column::PlaylistId.eq(playlist.id))
            .exec(&connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        playlists::Entity::delete_by_id(playlist.id)
            .exec(&connection)
            .await
            .map(|result| result.rows_affected)
            .map_err(|err| MeloError::Message(err.to_string()))
    }

    /// 重命名静态歌单，新名称冲突时返回 `playlist_conflict`。
    ///
    /// # 参数
    /// - `old`：原歌单名
    /// - `new`：新歌单名
    ///
    /// # 返回值
    /// - `MeloResult<()>`：重命名结果
    pub async fn rename_static(&self, old: &str, new: &str) -> MeloResult<()> {
        if old == new {
            return Ok(());
        }

        let connection = connect(&self.settings).await?;
        let playlist = playlists::Entity::find()
            .filter(playlists::Column::Name.eq(old))
            .filter(playlists::Column::Kind.eq("static"))
            .one(&connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?
            .ok_or_else(|| MeloError::Message("playlist_not_found".to_string()))?;

        let conflict = playlists::Entity::find()
            .filter(playlists::Column::Name.eq(new))
            .one(&connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        if conflict.is_some() {
            return Err(MeloError::Message("playlist_conflict".to_string()));
        }

        let mut model: playlists::ActiveModel = playlist.into_active_model();
        model.name = Set(new.to_string());
        model.updated_at = Set(crate::core::db::now_text());
        model
            .update(&connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(())
    }

    /// 从静态歌单中移除指定歌曲。
    ///
    /// # 参数
    /// - `name`：歌单名
    /// - `song_ids`：待移除的歌曲 ID
    ///
    /// # 返回值
    /// - `MeloResult<u64>`：实际删除的条目数
    pub async fn remove_songs(&self, name: &str, song_ids: &[i64]) -> MeloResult<u64> {
        if song_ids.is_empty() {
            return Ok(0);
        }

        let connection = connect(&self.settings).await?;
        let playlist = playlists::Entity::find()
            .filter(playlists::Column::Name.eq(name))
            .filter(playlists::Column::Kind.eq("static"))
            .one(&connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?
            .ok_or_else(|| MeloError::Message("playlist_not_found".to_string()))?;

        let result = playlist_entries::Entity::delete_many()
            .filter(playlist_entries::Column::PlaylistId.eq(playlist.id))
            .filter(playlist_entries::Column::SongId.is_in(song_ids.to_vec()))
            .exec(&connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        // 删除后重排 position，保证后续 add 的序号连续。
        let remaining = playlist_entries::Entity::find()
            .filter(playlist_entries::Column::PlaylistId.eq(playlist.id))
            .all(&connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        let mut ordered = remaining;
        ordered.sort_by_key(|entry| entry.position);
        for (index, entry) in ordered.into_iter().enumerate() {
            if entry.position == index as i64 {
                continue;
            }
            let mut model: playlist_entries::ActiveModel = entry.into_active_model();
            model.position = Set(index as i64);
            model
                .update(&connection)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
        }

        Ok(result.rows_affected)
    }

    /// 按名称查找已持久化歌单。
    ///
    /// # 参数
    /// - `name`：歌单名
    ///
    /// # 返回值
    /// - `MeloResult<Option<StoredPlaylist>>`：命中的歌单
    pub async fn find_by_name(&self, name: &str) -> MeloResult<Option<StoredPlaylist>> {
        let connection = connect(&self.settings).await?;
        let playlist = playlists::Entity::find()
            .filter(playlists::Column::Name.eq(name))
            .one(&connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        Ok(playlist.map(|model| StoredPlaylist {
            id: model.id,
            name: model.name,
            kind: model.kind,
            visible: model.visible,
        }))
    }

    /// 列出静态歌单摘要。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<Vec<StaticPlaylistSummary>>`：静态歌单摘要列表
    pub async fn list_static(&self) -> MeloResult<Vec<StaticPlaylistSummary>> {
        let connection = connect(&self.settings).await?;
        let rows = connection
            .query_all(Statement::from_string(
                DatabaseBackend::Sqlite,
                "SELECT playlists.name AS name, COUNT(playlist_entries.id) AS count
                 FROM playlists
                 LEFT JOIN playlist_entries ON playlist_entries.playlist_id = playlists.id
                 WHERE playlists.kind = 'static'
                 GROUP BY playlists.id
                 ORDER BY playlists.name ASC"
                    .to_string(),
            ))
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        rows.into_iter()
            .map(|row| {
                Ok(StaticPlaylistSummary {
                    name: row.try_get("", "name")?,
                    count: row.try_get::<i64>("", "count")? as usize,
                })
            })
            .collect::<Result<Vec<_>, sea_orm::DbErr>>()
            .map_err(|err| MeloError::Message(err.to_string()))
    }

    /// 列出所有可见的已持久化歌单摘要。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<Vec<StoredPlaylistSummary>>`：可见歌单摘要列表
    pub async fn list_visible(&self) -> MeloResult<Vec<StoredPlaylistSummary>> {
        let connection = connect(&self.settings).await?;
        let rows = connection
            .query_all(Statement::from_string(
                DatabaseBackend::Sqlite,
                "SELECT playlists.name AS name, playlists.kind AS kind, COUNT(playlist_entries.id) AS count
                 FROM playlists
                 LEFT JOIN playlist_entries ON playlist_entries.playlist_id = playlists.id
                 WHERE playlists.visible = 1
                 GROUP BY playlists.id
                 ORDER BY playlists.name ASC"
                    .to_string(),
            ))
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        rows.into_iter()
            .map(|row| {
                Ok(StoredPlaylistSummary {
                    name: row.try_get("", "name")?,
                    kind: row.try_get("", "kind")?,
                    count: row.try_get::<i64>("", "count")? as usize,
                })
            })
            .collect::<Result<Vec<_>, sea_orm::DbErr>>()
            .map_err(|err| MeloError::Message(err.to_string()))
    }

    /// 复用或创建临时歌单，并重建其成员关系。
    ///
    /// # 参数
    /// - `name`：歌单显示名
    /// - `source_kind`：来源类型
    /// - `source_key`：来源唯一键
    /// - `visible`：是否在常规列表中可见
    /// - `expires_at`：可选过期时间
    /// - `song_ids`：歌单成员歌曲 ID 列表
    ///
    /// # 返回值
    /// - `MeloResult<StoredPlaylist>`：写入后的歌单记录
    pub async fn upsert_ephemeral(
        &self,
        name: &str,
        source_kind: &str,
        source_key: &str,
        visible: bool,
        expires_at: Option<&str>,
        song_ids: &[i64],
    ) -> MeloResult<StoredPlaylist> {
        let connection = connect(&self.settings).await?;
        // 后台补扫会频繁刷新临时歌单；这里必须保证读侧看不到“先删后重建”的半更新状态。
        let txn = connection
            .begin()
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let now = crate::core::db::now_text();

        let existing = playlists::Entity::find()
            .filter(playlists::Column::Kind.eq("ephemeral"))
            .filter(playlists::Column::SourceKind.eq(source_kind))
            .filter(playlists::Column::SourceKey.eq(source_key))
            .one(&txn)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        let playlist_id = if let Some(existing) = existing {
            let playlist_id = existing.id;
            let mut model: playlists::ActiveModel = existing.into_active_model();
            model.name = Set(name.to_string());
            model.description = Set(None);
            model.visible = Set(visible);
            model.expires_at = Set(expires_at.map(ToString::to_string));
            model.last_activated_at = Set(Some(now.clone()));
            model.updated_at = Set(now.clone());
            model
                .update(&txn)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;

            playlist_entries::Entity::delete_many()
                .filter(playlist_entries::Column::PlaylistId.eq(playlist_id))
                .exec(&txn)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;

            playlist_id
        } else {
            playlists::ActiveModel {
                name: Set(name.to_string()),
                description: Set(None),
                kind: Set("ephemeral".to_string()),
                source_kind: Set(Some(source_kind.to_string())),
                source_key: Set(Some(source_key.to_string())),
                visible: Set(visible),
                expires_at: Set(expires_at.map(ToString::to_string)),
                last_activated_at: Set(Some(now.clone())),
                created_at: Set(now.clone()),
                updated_at: Set(now.clone()),
                ..Default::default()
            }
            .insert(&txn)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?
            .id
        };

        for (position, song_id) in song_ids.iter().enumerate() {
            playlist_entries::ActiveModel {
                playlist_id: Set(playlist_id),
                song_id: Set(*song_id),
                position: Set(position as i64),
                added_at: Set(now.clone()),
                ..Default::default()
            }
            .insert(&txn)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        }

        txn.commit()
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        Ok(StoredPlaylist {
            id: playlist_id,
            name: name.to_string(),
            kind: "ephemeral".to_string(),
            visible,
        })
    }

    /// 将临时歌单提升为正式静态歌单。
    ///
    /// # 参数
    /// - `source_key`：来源唯一键
    /// - `new_name`：新的静态歌单名
    ///
    /// # 返回值
    /// - `MeloResult<()>`：提升结果
    pub async fn promote_ephemeral(&self, source_key: &str, new_name: &str) -> MeloResult<()> {
        let connection = connect(&self.settings).await?;
        let playlist = playlists::Entity::find()
            .filter(playlists::Column::Kind.eq("ephemeral"))
            .filter(playlists::Column::SourceKey.eq(source_key))
            .one(&connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?
            .ok_or_else(|| MeloError::Message(format!("未找到临时歌单: {source_key}")))?;

        let mut model: playlists::ActiveModel = playlist.into_active_model();
        model.name = Set(new_name.to_string());
        model.kind = Set("static".to_string());
        model.source_kind = Set(None);
        model.source_key = Set(None);
        model.visible = Set(true);
        model.expires_at = Set(None);
        model.last_activated_at = Set(None);
        model.updated_at = Set(crate::core::db::now_text());
        model
            .update(&connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(())
    }

    /// 清理已经过期的临时歌单。
    ///
    /// # 参数
    /// - `now_text`：用于比较的当前时间文本
    ///
    /// # 返回值
    /// - `MeloResult<u64>`：删除的歌单数量
    pub async fn cleanup_expired(&self, now_text: &str) -> MeloResult<u64> {
        let connection = connect(&self.settings).await?;
        playlists::Entity::delete_many()
            .filter(playlists::Column::Kind.eq("ephemeral"))
            .filter(playlists::Column::ExpiresAt.is_not_null())
            .filter(playlists::Column::ExpiresAt.lte(now_text))
            .exec(&connection)
            .await
            .map(|result| result.rows_affected)
            .map_err(|err| MeloError::Message(err.to_string()))
    }

    /// 预览静态歌单中的歌曲。
    ///
    /// # 参数
    /// - `name`：歌单名
    ///
    /// # 返回值
    /// - `MeloResult<Vec<SongRecord>>`：歌单歌曲列表
    pub async fn preview_static(
        &self,
        name: &str,
    ) -> MeloResult<Vec<crate::domain::library::repository::SongRecord>> {
        let connection = connect(&self.settings).await?;
        let rows = connection
            .query_all(Statement::from_sql_and_values(
                DatabaseBackend::Sqlite,
                "SELECT songs.id, songs.title, songs.lyrics, songs.lyrics_source_kind,
                        songs.duration_seconds, artists.name AS artist
                 FROM playlists
                 JOIN playlist_entries ON playlist_entries.playlist_id = playlists.id
                 JOIN songs ON songs.id = playlist_entries.song_id
                 LEFT JOIN artists ON artists.id = songs.artist_id
                 WHERE playlists.name = ?
                 ORDER BY playlist_entries.position ASC"
                    .to_string(),
                [name.into()],
            ))
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        rows.into_iter()
            .map(|row| {
                Ok(crate::domain::library::repository::SongRecord {
                    id: row.try_get("", "id")?,
                    title: row.try_get("", "title")?,
                    artist: row.try_get("", "artist").ok(),
                    duration_seconds: row.try_get("", "duration_seconds").ok(),
                    lyrics: row.try_get("", "lyrics")?,
                    lyrics_source_kind: row.try_get("", "lyrics_source_kind")?,
                })
            })
            .collect::<Result<Vec<_>, sea_orm::DbErr>>()
            .map_err(|err| MeloError::Message(err.to_string()))
    }

    /// 将 smart 歌单成员物化到 DB（kind=smart），返回 diff 统计。
    ///
    /// 不存在则创建；已存在则按目标 song_id 集合增删并重排 position。
    ///
    /// # 参数
    /// - `name`：smart 歌单名（与配置键一致）
    /// - `song_ids`：规则查询得到的目标成员（有序）
    ///
    /// # 返回值
    /// - `MeloResult<SmartSyncDiff>`：增删与总数
    pub async fn materialize_smart_members(
        &self,
        name: &str,
        song_ids: &[i64],
    ) -> MeloResult<SmartSyncDiff> {
        let connection = connect(&self.settings).await?;
        let txn = connection
            .begin()
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let now = crate::core::db::now_text();

        let existing = playlists::Entity::find()
            .filter(playlists::Column::Name.eq(name))
            .one(&txn)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        let playlist_id = match existing {
            Some(model) if model.kind == "smart" => {
                let playlist_id = model.id;
                let mut active: playlists::ActiveModel = model.into_active_model();
                active.updated_at = Set(now.clone());
                active
                    .update(&txn)
                    .await
                    .map_err(|err| MeloError::Message(err.to_string()))?;
                playlist_id
            }
            Some(model) if model.kind == "static" || model.kind == "ephemeral" => {
                return Err(MeloError::Message("playlist_conflict".to_string()));
            }
            Some(model) => {
                // 其他 kind 一律冲突，避免覆盖。
                let _ = model;
                return Err(MeloError::Message("playlist_conflict".to_string()));
            }
            None => {
                playlists::ActiveModel {
                    name: Set(name.to_string()),
                    description: Set(Some("smart".to_string())),
                    kind: Set("smart".to_string()),
                    source_kind: Set(Some("smart".to_string())),
                    source_key: Set(Some(name.to_string())),
                    visible: Set(true),
                    expires_at: Set(None),
                    last_activated_at: Set(None),
                    created_at: Set(now.clone()),
                    updated_at: Set(now.clone()),
                    ..Default::default()
                }
                .insert(&txn)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?
                .id
            }
        };

        let current_entries = playlist_entries::Entity::find()
            .filter(playlist_entries::Column::PlaylistId.eq(playlist_id))
            .all(&txn)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let current_ids: std::collections::HashSet<i64> =
            current_entries.iter().map(|entry| entry.song_id).collect();
        let target_ids: std::collections::HashSet<i64> = song_ids.iter().copied().collect();

        let removed = current_ids.difference(&target_ids).count();
        let added = target_ids.difference(&current_ids).count();

        // 全量重建 entries，保证顺序与 query 结果一致。
        playlist_entries::Entity::delete_many()
            .filter(playlist_entries::Column::PlaylistId.eq(playlist_id))
            .exec(&txn)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        for (position, song_id) in song_ids.iter().enumerate() {
            playlist_entries::ActiveModel {
                playlist_id: Set(playlist_id),
                song_id: Set(*song_id),
                position: Set(position as i64),
                added_at: Set(now.clone()),
                ..Default::default()
            }
            .insert(&txn)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        }

        txn.commit()
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        Ok(SmartSyncDiff {
            added,
            removed,
            total: song_ids.len(),
        })
    }

    /// 读取已物化歌单的成员 song_id（按 position）。
    ///
    /// # 参数
    /// - `name`：歌单名
    ///
    /// # 返回值
    /// - `MeloResult<Vec<i64>>`：成员 ID；不存在则空
    pub async fn list_entry_song_ids(&self, name: &str) -> MeloResult<Vec<i64>> {
        let connection = connect(&self.settings).await?;
        let Some(playlist) = playlists::Entity::find()
            .filter(playlists::Column::Name.eq(name))
            .one(&connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?
        else {
            return Ok(Vec::new());
        };

        let entries = playlist_entries::Entity::find()
            .filter(playlist_entries::Column::PlaylistId.eq(playlist.id))
            .all(&connection)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        let mut ordered = entries;
        ordered.sort_by_key(|entry| entry.position);
        Ok(ordered.into_iter().map(|entry| entry.song_id).collect())
    }
}
