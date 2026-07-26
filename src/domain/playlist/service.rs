use crate::core::config::settings::Settings;
use crate::core::error::{MeloError, MeloResult};
use crate::core::model::player::QueueItem;
use crate::domain::events::{EventBus, PlaylistEvent, PlaylistMutationAction};
use crate::domain::library::repository::{ArtworkRefRecord, LibraryRepository, SongRecord};
use crate::domain::playlist::query::SmartQuery;
use crate::domain::playlist::repository::{PlaylistRepository, StoredPlaylist};

/// 统一后的歌单摘要。
#[derive(Debug, Clone)]
pub struct PlaylistSummary {
    /// 歌单名称。
    pub name: String,
    /// 歌单类型。
    pub kind: String,
    /// 歌曲数。
    pub count: usize,
}

/// 歌单载入队列模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadMode {
    /// 追加到队尾。
    Append,
    /// 清空后替换整个队列。
    Replace,
}

/// 歌单载入队列结果。
#[derive(Debug, Clone)]
pub struct PlaylistLoadResult {
    /// 歌单名。
    pub name: String,
    /// 载入模式。
    pub mode: LoadMode,
    /// 载入曲目数。
    pub count: usize,
    /// 是否触发了播放。
    pub played: bool,
}

/// smart 歌单同步结果（domain → API/CLI）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmartSyncResult {
    /// 同步目标名；全量同步时为 None。
    pub name: Option<String>,
    /// 固定 `smart`。
    pub kind: String,
    /// 无成员 diff 时为 true（语义=unchanged，非功能未实现）。
    pub noop: bool,
    /// 新增成员数。
    pub added: usize,
    /// 移除成员数。
    pub removed: usize,
    /// 同步后总成员数（全量时为各 smart total 之和）。
    pub total: usize,
    /// `synced` 或 `unchanged`。
    pub message: String,
}

/// 歌单服务，统一处理 static 与 smart 两种来源。
#[derive(Clone)]
pub struct PlaylistService {
    settings: Settings,
    repository: PlaylistRepository,
    library_repository: LibraryRepository,
    /// 可选事件总线；未注入时关键写不广播。
    events: Option<EventBus>,
}

impl PlaylistService {
    /// 创建新的歌单服务。
    ///
    /// # 参数
    /// - `settings`：全局配置
    ///
    /// # 返回
    /// - `Self`：歌单服务
    pub fn new(settings: Settings) -> Self {
        let repository = PlaylistRepository::new(settings.clone());
        let library_repository = LibraryRepository::new(settings.clone());
        Self {
            settings,
            repository,
            library_repository,
            events: None,
        }
    }

    /// 挂载领域事件总线，使关键写操作可广播。
    ///
    /// # 参数
    /// - `events`：共享事件总线
    ///
    /// # 返回值
    /// - `Self`：挂载后的服务
    pub fn with_events(mut self, events: EventBus) -> Self {
        self.events = Some(events);
        self
    }

    /// 发布歌单变更事件；未挂载总线时为 no-op。
    ///
    /// # 参数
    /// - `name`：歌单名
    /// - `kind`：歌单类型
    /// - `action`：变更动作
    ///
    /// # 返回值
    /// - 无
    fn publish_mutated(&self, name: &str, kind: &str, action: PlaylistMutationAction) {
        if let Some(events) = &self.events {
            events.publish_playlist(PlaylistEvent::PlaylistMutated {
                name: name.to_string(),
                kind: kind.to_string(),
                action,
            });
        }
    }

    fn current_settings(&self) -> MeloResult<Settings> {
        // 测试 harness 把 config.toml 写在数据库同目录；优先读该文件，
        // 避免并行测试通过全局 MELO_CONFIG 互相踩踏。
        if let Some(parent) = self.settings.database.path.parent() {
            let local_config = parent.join("config.toml");
            if local_config.is_file()
                && let Ok(settings) = Settings::load_from_path(&local_config)
            {
                return Ok(settings);
            }
        }
        match Settings::load() {
            Ok(settings) => Ok(settings),
            Err(_) => Ok(self.settings.clone()),
        }
    }

    /// 创建静态歌单。
    ///
    /// # 参数
    /// - `name`：歌单名
    /// - `description`：可选描述
    ///
    /// # 返回
    /// - `MeloResult<()>`：创建结果
    pub async fn create_static(&self, name: &str, description: Option<&str>) -> MeloResult<()> {
        self.repository.create_static(name, description).await?;
        self.publish_mutated(name, "static", PlaylistMutationAction::Created);
        Ok(())
    }

    /// 向静态歌单添加歌曲。
    ///
    /// # 参数
    /// - `name`：歌单名
    /// - `song_ids`：歌曲 ID 列表
    ///
    /// # 返回
    /// - `MeloResult<()>`：写入结果
    pub async fn add_songs(&self, name: &str, song_ids: &[i64]) -> MeloResult<()> {
        self.repository.add_songs(name, song_ids).await?;
        self.publish_mutated(name, "static", PlaylistMutationAction::Added);
        Ok(())
    }

    /// 删除静态歌单。
    ///
    /// # 参数
    /// - `name`：歌单名
    ///
    /// # 返回值
    /// - `MeloResult<u64>`：删除的歌单行数
    pub async fn delete(&self, name: &str) -> MeloResult<u64> {
        let affected = self.repository.delete_static(name).await?;
        if affected > 0 {
            self.publish_mutated(name, "static", PlaylistMutationAction::Deleted);
        }
        Ok(affected)
    }

    /// 重命名静态歌单。
    ///
    /// # 参数
    /// - `old`：原名称
    /// - `new`：新名称
    ///
    /// # 返回值
    /// - `MeloResult<()>`：重命名结果
    pub async fn rename(&self, old: &str, new: &str) -> MeloResult<()> {
        self.repository.rename_static(old, new).await?;
        self.publish_mutated(new, "static", PlaylistMutationAction::Renamed);
        Ok(())
    }

    /// 从静态歌单移除歌曲。
    ///
    /// # 参数
    /// - `name`：歌单名
    /// - `song_ids`：歌曲 ID 列表
    ///
    /// # 返回值
    /// - `MeloResult<u64>`：实际移除条数
    pub async fn remove_songs(&self, name: &str, song_ids: &[i64]) -> MeloResult<u64> {
        let affected = self.repository.remove_songs(name, song_ids).await?;
        if affected > 0 {
            self.publish_mutated(name, "static", PlaylistMutationAction::Removed);
        }
        Ok(affected)
    }

    /// 将歌单载入播放队列。
    ///
    /// # 参数
    /// - `name`：歌单名
    /// - `mode`：追加或替换
    /// - `play`：是否立即起播
    /// - `player`：播放器服务
    ///
    /// # 返回值
    /// - `MeloResult<PlaylistLoadResult>`：载入结果
    pub async fn load_to_queue(
        &self,
        name: &str,
        mode: LoadMode,
        play: bool,
        player: &crate::domain::player::service::PlayerService,
    ) -> MeloResult<PlaylistLoadResult> {
        let items = self.queue_items(name).await?;
        if items.is_empty() {
            return Err(MeloError::Message("playlist_empty".to_string()));
        }

        let count = items.len();
        match mode {
            LoadMode::Replace => {
                // clear + append 保证不强制起播；play=true 时再显式 play_index(0)。
                player.clear().await?;
                for item in items {
                    player.append(item).await?;
                }
            }
            LoadMode::Append => {
                for item in items {
                    player.append(item).await?;
                }
            }
        }

        if play {
            // Replace 从 0 起播；Append 也按设计统一从队首起播。
            player.play_index(0).await?;
        }

        Ok(PlaylistLoadResult {
            name: name.to_string(),
            mode,
            count,
            played: play,
        })
    }

    /// 解析歌单类型（static / smart / ephemeral）。
    ///
    /// # 参数
    /// - `name`：歌单名
    ///
    /// # 返回值
    /// - `MeloResult<Option<String>>`：命中时的 kind
    pub async fn resolve_kind(&self, name: &str) -> MeloResult<Option<String>> {
        let settings = self.current_settings()?;
        if settings.playlists.smart.contains_key(name) {
            return Ok(Some("smart".to_string()));
        }

        Ok(self
            .repository
            .find_by_name(name)
            .await?
            .map(|playlist| playlist.kind))
    }

    /// 复用或创建临时歌单。
    ///
    /// # 参数
    /// - `name`：歌单显示名
    /// - `source_kind`：来源类型
    /// - `source_key`：来源唯一键
    /// - `visible`：是否在常规列表中可见
    /// - `expires_at`：可选过期时间
    /// - `song_ids`：歌单成员歌曲 ID 列表
    ///
    /// # 返回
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
        self.repository
            .upsert_ephemeral(name, source_kind, source_key, visible, expires_at, song_ids)
            .await
    }

    /// 列出 static + visible ephemeral + smart 统一视图。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回
    /// - `MeloResult<Vec<PlaylistSummary>>`：统一歌单摘要
    pub async fn list_all(&self) -> MeloResult<Vec<PlaylistSummary>> {
        // 已物化的 smart 行不在此重复列出；smart 统一从配置叠加。
        let mut playlists = self
            .repository
            .list_visible()
            .await?
            .into_iter()
            .filter(|playlist| playlist.kind != "smart")
            .map(|playlist| PlaylistSummary {
                name: playlist.name,
                kind: playlist.kind,
                count: playlist.count,
            })
            .collect::<Vec<_>>();

        let settings = self.current_settings()?;
        for (name, definition) in settings.playlists.smart {
            let query = SmartQuery::parse(&definition.query)?;
            playlists.push(PlaylistSummary {
                name,
                kind: "smart".to_string(),
                count: self.library_repository.count_by_query(&query).await?,
            });
        }

        Ok(playlists)
    }

    /// 列出所有在常规列表中可见的已持久化歌单。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回
    /// - `MeloResult<Vec<PlaylistSummary>>`：可见歌单摘要
    pub async fn list_visible(&self) -> MeloResult<Vec<PlaylistSummary>> {
        self.repository.list_visible().await.map(|playlists| {
            playlists
                .into_iter()
                .map(|playlist| PlaylistSummary {
                    name: playlist.name,
                    kind: playlist.kind,
                    count: playlist.count,
                })
                .collect()
        })
    }

    /// 将临时歌单提升为正式静态歌单。
    ///
    /// # 参数
    /// - `source_key`：来源唯一键
    /// - `new_name`：新的静态歌单名
    ///
    /// # 返回
    /// - `MeloResult<()>`：提升结果
    pub async fn promote_ephemeral(&self, source_key: &str, new_name: &str) -> MeloResult<()> {
        self.repository
            .promote_ephemeral(source_key, new_name)
            .await
    }

    /// 清理已经过期的临时歌单。
    ///
    /// # 参数
    /// - `now_text`：当前时间文本
    ///
    /// # 返回
    /// - `MeloResult<u64>`：删除数量
    pub async fn cleanup_expired(&self, now_text: &str) -> MeloResult<u64> {
        self.repository.cleanup_expired(now_text).await
    }

    /// 预览歌单内容。
    ///
    /// # 参数
    /// - `name`：歌单名
    ///
    /// # 返回
    /// - `MeloResult<Vec<SongRecord>>`：歌单歌曲列表
    pub async fn preview(&self, name: &str) -> MeloResult<Vec<SongRecord>> {
        let settings = self.current_settings()?;
        if let Some(definition) = settings.playlists.smart.get(name) {
            let query = SmartQuery::parse(&definition.query)?;
            return self.library_repository.list_by_query(&query).await;
        }

        self.repository.preview_static(name).await
    }

    /// 按歌曲 ID 读取一条歌曲记录。
    ///
    /// # 参数
    /// - `song_id`：歌曲 ID
    ///
    /// # 返回
    /// - `MeloResult<Option<SongRecord>>`：命中的歌曲记录
    pub async fn song_record(&self, song_id: i64) -> MeloResult<Option<SongRecord>> {
        Ok(self
            .library_repository
            .list_songs()
            .await?
            .into_iter()
            .find(|song| song.id == song_id))
    }

    /// 按歌曲 ID 读取封面引用。
    ///
    /// # 参数
    /// - `song_id`：歌曲 ID
    ///
    /// # 返回
    /// - `MeloResult<Option<ArtworkRefRecord>>`：封面引用记录
    pub async fn artwork_for_song(&self, song_id: i64) -> MeloResult<Option<ArtworkRefRecord>> {
        self.library_repository.artwork_for_song(song_id).await
    }

    /// 将歌单内容转换成播放器队列项。
    ///
    /// # 参数
    /// - `name`：歌单名
    ///
    /// # 返回
    /// - `MeloResult<Vec<QueueItem>>`：播放器队列项列表
    pub async fn queue_items(&self, name: &str) -> MeloResult<Vec<QueueItem>> {
        let settings = self.current_settings()?;
        let song_ids = if let Some(definition) = settings.playlists.smart.get(name) {
            let query = SmartQuery::parse(&definition.query)?;
            self.library_repository
                .list_by_query(&query)
                .await?
                .into_iter()
                .map(|song| song.id)
                .collect::<Vec<_>>()
        } else {
            self.repository
                .preview_static(name)
                .await?
                .into_iter()
                .map(|song| song.id)
                .collect::<Vec<_>>()
        };

        self.library_repository
            .queue_items_by_song_ids(&song_ids)
            .await
    }

    /// 按稳定顺序返回指定来源中的曲目列表。
    ///
    /// # 参数
    /// - `name`：来源名称
    ///
    /// # 返回值
    /// - `MeloResult<Vec<QueueItem>>`：来源曲目列表
    pub async fn source_tracks(&self, name: &str) -> MeloResult<Vec<QueueItem>> {
        self.queue_items(name).await
    }

    /// 同步单个或全部 smart 歌单成员到 DB。
    ///
    /// - `None`：同步配置中全部 smart
    /// - `Some(name)`：仅同步该名；非 smart 返回 `playlist_not_smart`
    ///
    /// # 参数
    /// - `name`：可选歌单名
    ///
    /// # 返回值
    /// - `MeloResult<SmartSyncResult>`：聚合或单次同步结果
    pub async fn sync_smart(&self, name: Option<&str>) -> MeloResult<SmartSyncResult> {
        let settings = self.current_settings()?;
        match name {
            Some(name) => {
                if !settings.playlists.smart.contains_key(name) {
                    // 静态/未知名：明确拒绝，禁止假装成功。
                    if self.repository.find_by_name(name).await?.is_some() {
                        return Err(MeloError::Message("playlist_not_smart".to_string()));
                    }
                    return Err(MeloError::Message("playlist_not_found".to_string()));
                }
                self.sync_one_smart(name, &settings).await
            }
            None => {
                let mut added = 0usize;
                let mut removed = 0usize;
                let mut total = 0usize;
                let mut any_change = false;
                let names: Vec<String> = settings.playlists.smart.keys().cloned().collect();
                if names.is_empty() {
                    return Ok(SmartSyncResult {
                        name: None,
                        kind: "smart".to_string(),
                        noop: true,
                        added: 0,
                        removed: 0,
                        total: 0,
                        message: "unchanged".to_string(),
                    });
                }
                for smart_name in &names {
                    let one = self.sync_one_smart(smart_name, &settings).await?;
                    added += one.added;
                    removed += one.removed;
                    total += one.total;
                    if !one.noop {
                        any_change = true;
                    }
                }
                Ok(SmartSyncResult {
                    name: None,
                    kind: "smart".to_string(),
                    noop: !any_change,
                    added,
                    removed,
                    total,
                    message: if any_change {
                        "synced".to_string()
                    } else {
                        "unchanged".to_string()
                    },
                })
            }
        }
    }

    /// 同步单个 smart 歌单。
    ///
    /// # 参数
    /// - `name`：smart 名
    /// - `settings`：含 smart 定义的配置
    ///
    /// # 返回值
    /// - `MeloResult<SmartSyncResult>`：同步结果
    async fn sync_one_smart(&self, name: &str, settings: &Settings) -> MeloResult<SmartSyncResult> {
        let definition = settings
            .playlists
            .smart
            .get(name)
            .ok_or_else(|| MeloError::Message("playlist_not_smart".to_string()))?;
        let query = SmartQuery::parse(&definition.query)?;
        let songs = self.library_repository.list_by_query(&query).await?;
        let song_ids: Vec<i64> = songs.into_iter().map(|song| song.id).collect();
        let diff = self
            .repository
            .materialize_smart_members(name, &song_ids)
            .await?;
        let noop = diff.added == 0 && diff.removed == 0;
        if !noop {
            self.publish_mutated(name, "smart", PlaylistMutationAction::Synced);
        }
        Ok(SmartSyncResult {
            name: Some(name.to_string()),
            kind: "smart".to_string(),
            noop,
            added: diff.added,
            removed: diff.removed,
            total: diff.total,
            message: if noop {
                "unchanged".to_string()
            } else {
                "synced".to_string()
            },
        })
    }
}
