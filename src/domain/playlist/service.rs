use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::core::config::settings::Settings;
use crate::core::db::connection::connect;
use crate::core::error::{MeloError, MeloResult};
use crate::core::model::player::QueueItem;
use crate::domain::events::{EventBus, PlaylistEvent, PlaylistMutationAction};
use crate::domain::library::repository::{ArtworkRefRecord, LibraryRepository, SongRecord};
use crate::domain::playlist::codec::{ExportPathMode, PlaylistFileFormat, export_playlist_content};
use crate::domain::playlist::folder::{
    FolderPlaylistSpec, LibraryFolderBrowseResponse, browse_library_folders, list_songs_for_folder,
    normalize_relative_dir, queue_items_for_folder, summarize_folders_batch,
};
use crate::domain::playlist::import::{
    ImportMatchOptions, PlaylistImportPreviewResult, TrackMatchIndex,
};
use crate::domain::playlist::query::SmartQuery;
use crate::domain::playlist::repository::{PlaylistRepository, StoredPlaylist};

/// 统一后的歌单摘要。
#[derive(Debug, Clone)]
pub struct PlaylistSummary {
    /// 歌单名称。
    pub name: String,
    /// 歌单类型（`static` / `folder` / `smart` / `ephemeral`）。
    pub kind: String,
    /// 歌曲数。
    pub count: usize,
    /// 累计总时长（秒）。
    pub total_duration_seconds: f64,
    /// 最近更新时间（RFC3339）。
    pub updated_at: Option<String>,
    /// 代表封面曲目 ID 列表（最多 4 个，按封面哈希/专辑去重）。
    pub cover_song_ids: Vec<i64>,
    /// 可选描述。
    pub description: Option<String>,
    /// 当 `kind == "folder"` 时附带绑定的目录与递归规则。
    pub folder_spec: Option<FolderPlaylistSpec>,
    /// 当 `kind == "smart"` 时附带关联的 `SmartQuery` 查询表达式。
    pub smart_query: Option<String>,
    /// 自定义封面 Blob SHA-256（位于 `BlobStore`）。
    pub cover_blob_sha256: Option<String>,
}

/// 歌单导入时的重名冲突处理策略。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum ImportConflictStrategy {
    /// 若已存在同名歌单，自动追加数字后缀（如 `歌单 (2)`）新建。
    #[default]
    Rename,
    /// 覆盖已有静态歌单的曲目列表。
    Replace,
    /// 跳过已存在的同名歌单。
    Skip,
}

/// 批量固定曲库顶层目录为文件夹歌单的结果摘要。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct BatchPinFoldersResult {
    /// 本次新固定的文件夹歌单名列表。
    pub created: Vec<String>,
    /// 已固定或被排除而跳过的目录名列表。
    pub skipped: Vec<String>,
}

/// 单次导入提交结果。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ImportCommitResult {
    /// 实际写入（或跳过）的歌单名。
    pub name: String,
    /// 写入的歌曲数量。
    pub imported_count: usize,
    /// 是否因重名策略为 `skip` 而跳过。
    pub skipped: bool,
}

/// 导出后的歌单文本及 HTTP 响应元信息。
#[derive(Debug, Clone)]
pub struct ExportedPlaylistFile {
    /// 建议下载文件名（含扩展名）。
    pub file_name: String,
    /// HTTP `Content-Type`。
    pub content_type: &'static str,
    /// UTF-8 歌单文件内容。
    pub content: String,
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

    /// 创建或更新持久化于 SQLite 的动态智能歌单（先校验 `SmartQuery` 合法性）。
    ///
    /// # 参数
    /// - `name`：智能歌单名称
    /// - `query`：`SmartQuery` 规则表达式（如 `tag:语言/日语 -tag:形式/伴奏 bpm>=140`）
    /// - `description`：可选描述
    ///
    /// # 返回值
    /// - `MeloResult<usize>`：当前规则实时命中的曲目数
    pub async fn create_or_update_smart(
        &self,
        name: &str,
        query: &str,
        description: Option<&str>,
    ) -> MeloResult<usize> {
        let trimmed_name = name.trim();
        let trimmed_query = query.trim();
        if trimmed_name.is_empty() {
            return Err(MeloError::Message("playlist_name_empty".to_string()));
        }
        if trimmed_query.is_empty() {
            return Err(MeloError::Message("smart_query_empty".to_string()));
        }
        let parsed = SmartQuery::parse(trimmed_query)?;
        self.repository
            .upsert_smart_playlist(trimmed_name, trimmed_query, description)
            .await?;
        let count = self.library_repository.count_by_query(&parsed).await?;
        self.publish_mutated(trimmed_name, "smart", PlaylistMutationAction::Created);
        Ok(count)
    }

    /// 解析单个智能歌单对应的 `SmartQuery` 字符串（优先 SQLite，回退 `config.toml`）。
    ///
    /// # 参数
    /// - `name`：歌单名
    ///
    /// # 返回值
    /// - `MeloResult<Option<String>>`：命中智能歌单时返回查询表达式
    pub async fn resolve_smart_query(&self, name: &str) -> MeloResult<Option<String>> {
        if let Some((query, _)) = self.repository.find_db_smart_query(name).await? {
            return Ok(Some(query));
        }
        let settings = self.current_settings()?;
        Ok(settings
            .playlists
            .smart
            .get(name)
            .map(|def| def.query.clone()))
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

    /// 删除静态或文件夹动态歌单。
    ///
    /// # 参数
    /// - `name`：歌单名
    ///
    /// # 返回值
    /// - `MeloResult<u64>`：删除的歌单行数
    pub async fn delete(&self, name: &str) -> MeloResult<u64> {
        let (affected, kind) = self.repository.delete_static_or_folder(name).await?;
        if affected > 0 {
            self.publish_mutated(name, &kind, PlaylistMutationAction::Deleted);
        }
        Ok(affected)
    }

    /// 重命名静态或文件夹动态歌单。
    ///
    /// # 参数
    /// - `old`：原名称
    /// - `new`：新名称
    ///
    /// # 返回值
    /// - `MeloResult<()>`：重命名结果
    pub async fn rename(&self, old: &str, new: &str) -> MeloResult<()> {
        let kind = self.repository.rename_static_or_folder(old, new).await?;
        self.publish_mutated(new, &kind, PlaylistMutationAction::Renamed);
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
        if matches!(mode, LoadMode::Replace) {
            player.clear().await?;
        }
        player.append_batch(items).await?;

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

    /// 按歌单 ID 批量追加补扫结果，不重建之前已经就绪的成员。
    pub async fn append_ephemeral(&self, playlist_id: i64, song_ids: &[i64]) -> MeloResult<()> {
        self.repository
            .append_ephemeral(playlist_id, song_ids)
            .await
    }

    /// 列出 static + folder + visible ephemeral + smart 统一视图。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<Vec<PlaylistSummary>>`：统一歌单摘要
    pub async fn list_all(&self) -> MeloResult<Vec<PlaylistSummary>> {
        // 已物化的 smart 行不在此重复列出；smart 统一从配置叠加。
        let stored = self.repository.list_visible().await?;
        let mut folder_items = Vec::new();
        for item in &stored {
            if item.kind == "folder"
                && let Some(raw_key) = item.source_key.as_deref()
                && let Ok(spec) = serde_json::from_str::<FolderPlaylistSpec>(raw_key)
            {
                folder_items.push((item.name.clone(), spec));
            }
        }
        let folder_stats = if folder_items.is_empty() {
            HashMap::new()
        } else {
            let pool = connect(&self.settings).await?;
            summarize_folders_batch(&pool, &self.library_repository, &folder_items).await?
        };
        let folder_spec_map: HashMap<String, FolderPlaylistSpec> =
            folder_items.into_iter().collect();

        let mut playlists = stored
            .into_iter()
            .filter(|playlist| playlist.kind != "smart")
            .map(|playlist| {
                let folder_spec = folder_spec_map.get(&playlist.name).cloned();
                let (count, total_duration_seconds, updated_at, cover_song_ids) =
                    if playlist.kind == "folder" {
                        let stats = folder_stats.get(&playlist.name);
                        let latest = match (
                            playlist.updated_at.as_deref(),
                            stats.and_then(|s| s.latest_added_at.as_deref()),
                        ) {
                            (Some(a), Some(b)) => Some(a.max(b).to_string()),
                            (Some(a), None) => Some(a.to_string()),
                            (None, Some(b)) => Some(b.to_string()),
                            (None, None) => None,
                        };
                        (
                            stats.map_or(0, |s| s.count),
                            stats.map_or(0.0, |s| s.total_duration_seconds),
                            latest,
                            stats.map_or_else(Vec::new, |s| s.cover_song_ids.clone()),
                        )
                    } else {
                        (
                            playlist.count,
                            playlist.total_duration_seconds,
                            playlist.updated_at,
                            playlist.cover_song_ids,
                        )
                    };
                PlaylistSummary {
                    name: playlist.name,
                    kind: playlist.kind,
                    count,
                    total_duration_seconds,
                    updated_at,
                    cover_song_ids,
                    description: playlist.description,
                    folder_spec,
                    smart_query: None,
                    cover_blob_sha256: playlist.cover_blob_sha256,
                }
            })
            .collect::<Vec<_>>();

        // 1. 先叠加 SQLite 中持久化的用户自定义智能歌单
        let mut seen_smart_names = std::collections::HashSet::new();
        for (name, query_str, description, updated_at, cover_blob_sha256) in
            self.repository.list_db_smart_playlists().await?
        {
            if let Ok(query) = SmartQuery::parse(&query_str) {
                let (count, total_duration_seconds, latest_song_at, cover_song_ids) =
                    self.library_repository.summarize_by_query(&query).await?;
                seen_smart_names.insert(name.clone());
                playlists.push(PlaylistSummary {
                    name,
                    kind: "smart".to_string(),
                    count,
                    total_duration_seconds,
                    updated_at: updated_at.or(latest_song_at),
                    cover_song_ids,
                    description,
                    folder_spec: None,
                    smart_query: Some(query_str),
                    cover_blob_sha256,
                });
            }
        }

        // 2. 再叠加 config.toml 中声明的静态配置智能歌单（同名去重）
        let settings = self.current_settings()?;
        for (name, definition) in settings.playlists.smart {
            if seen_smart_names.contains(&name) {
                continue;
            }
            let query = SmartQuery::parse(&definition.query)?;
            let (count, total_duration_seconds, updated_at, cover_song_ids) =
                self.library_repository.summarize_by_query(&query).await?;
            playlists.push(PlaylistSummary {
                name,
                kind: "smart".to_string(),
                count,
                total_duration_seconds,
                updated_at,
                cover_song_ids,
                description: definition.description,
                folder_spec: None,
                smart_query: Some(definition.query),
                cover_blob_sha256: None,
            });
        }

        Ok(playlists)
    }

    /// 列出所有在常规列表中可见的已持久化歌单。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<Vec<PlaylistSummary>>`：可见歌单摘要
    pub async fn list_visible(&self) -> MeloResult<Vec<PlaylistSummary>> {
        self.repository.list_visible().await.map(|playlists| {
            playlists
                .into_iter()
                .map(|playlist| {
                    let folder_spec = if playlist.kind == "folder" {
                        playlist
                            .source_key
                            .as_deref()
                            .and_then(|s| serde_json::from_str::<FolderPlaylistSpec>(s).ok())
                    } else {
                        None
                    };
                    PlaylistSummary {
                        name: playlist.name,
                        kind: playlist.kind,
                        count: playlist.count,
                        total_duration_seconds: playlist.total_duration_seconds,
                        updated_at: playlist.updated_at,
                        cover_song_ids: playlist.cover_song_ids,
                        description: playlist.description,
                        folder_spec,
                        smart_query: None,
                        cover_blob_sha256: playlist.cover_blob_sha256,
                    }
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
    /// # 返回值
    /// - `MeloResult<Vec<SongRecord>>`：歌单歌曲列表
    pub async fn preview(&self, name: &str) -> MeloResult<Vec<SongRecord>> {
        if let Some(raw_query) = self.resolve_smart_query(name).await? {
            let query = SmartQuery::parse(&raw_query)?;
            return self.library_repository.list_by_query(&query).await;
        }
        if let Some(stored) = self.repository.find_by_name(name).await?
            && stored.kind == "folder"
            && let Some(raw_key) = stored.source_key.as_deref()
        {
            let spec: FolderPlaylistSpec = serde_json::from_str(raw_key)
                .map_err(|err| MeloError::Message(format!("invalid_folder_spec:{err}")))?;
            let pool = connect(&self.settings).await?;
            return list_songs_for_folder(&pool, &self.library_repository, &spec).await;
        }

        self.repository.preview_static(name).await
    }

    /// 按名称查询单个歌单的持久化元信息（描述、`FolderPlaylistSpec` 与自定义封面 SHA-256）。
    pub async fn stored_meta(&self, name: &str) -> MeloResult<Option<StoredPlaylist>> {
        self.repository.find_by_name(name).await
    }

    /// 设置或移除指定歌单的自定义封面 Blob 引用，并广播歌单变更事件。
    pub async fn set_cover_blob(
        &self,
        name: &str,
        cover_blob_sha256: Option<&str>,
    ) -> MeloResult<Option<String>> {
        let prev = self
            .repository
            .set_cover_blob(name, cover_blob_sha256)
            .await?;
        if let Some(events) = &self.events {
            events.publish_playlist(PlaylistEvent::PlaylistMutated {
                name: name.to_string(),
                kind: "static".to_string(),
                action: PlaylistMutationAction::Synced,
            });
        }
        Ok(prev)
    }

    /// 按歌曲 ID 读取一条歌曲记录。
    ///
    /// # 参数
    /// - `song_id`：歌曲 ID
    ///
    /// # 返回
    /// - `MeloResult<Option<SongRecord>>`：命中的歌曲记录
    pub async fn song_record(&self, song_id: i64) -> MeloResult<Option<SongRecord>> {
        self.library_repository.song_by_id(song_id).await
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
    /// # 返回值
    /// - `MeloResult<Vec<QueueItem>>`：播放器队列项列表
    pub async fn queue_items(&self, name: &str) -> MeloResult<Vec<QueueItem>> {
        if let Some(raw_query) = self.resolve_smart_query(name).await? {
            let query = SmartQuery::parse(&raw_query)?;
            return self.library_repository.queue_for_query(&query).await;
        }
        if let Some(stored) = self.repository.find_by_name(name).await?
            && stored.kind == "folder"
            && let Some(raw_key) = stored.source_key.as_deref()
        {
            let spec: FolderPlaylistSpec = serde_json::from_str(raw_key)
                .map_err(|err| MeloError::Message(format!("invalid_folder_spec:{err}")))?;
            let pool = connect(&self.settings).await?;
            return queue_items_for_folder(&pool, &self.library_repository, &spec).await;
        }
        self.repository.queue_items(name).await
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

    /// 浏览曲库根目录下的文件夹层级与曲目列表（附带已固定文件夹歌单标记）。
    ///
    /// # 参数
    /// - `root_id`：可选根目录 ID
    /// - `raw_dir`：可选相对目录路径
    /// - `recursive`：是否递归包含子目录歌曲
    ///
    /// # 返回值
    /// - `MeloResult<LibraryFolderBrowseResponse>`：文件夹视图快照
    pub async fn browse_folders(
        &self,
        root_id: Option<i64>,
        raw_dir: Option<&str>,
        recursive: bool,
    ) -> MeloResult<LibraryFolderBrowseResponse> {
        let pool = connect(&self.settings).await?;
        let pinned_specs = self.repository.list_folder_specs().await?;
        let mut pinned_map = HashMap::with_capacity(pinned_specs.len());
        for (name, _, spec) in pinned_specs {
            if let Ok(norm) = normalize_relative_dir(&spec.relative_dir) {
                pinned_map.insert((spec.root_id, norm), name);
            }
        }
        browse_library_folders(
            &pool,
            &self.library_repository,
            root_id,
            raw_dir,
            recursive,
            &pinned_map,
        )
        .await
    }

    /// 将指定曲库文件夹固定为动态文件夹歌单（`kind = 'folder'`，默认递归）。
    ///
    /// # 参数
    /// - `root_id`：曲库根目录 ID
    /// - `raw_dir`：相对目录路径
    /// - `requested_name`：可选自定义歌单名（留空时自动取目录尾名）
    /// - `recursive`：是否递归包含子目录（默认 `true`）
    /// - `description`：可选描述
    ///
    /// # 返回值
    /// - `MeloResult<(String, FolderPlaylistSpec)>`：创建后的歌单名与规则
    pub async fn pin_folder(
        &self,
        root_id: i64,
        raw_dir: &str,
        requested_name: Option<&str>,
        recursive: bool,
        description: Option<&str>,
    ) -> MeloResult<(String, FolderPlaylistSpec)> {
        let Some(root) = self.library_repository.get_library_root(root_id).await? else {
            return Err(MeloError::Message(format!(
                "library_root_not_found:{root_id}"
            )));
        };
        let relative_dir = normalize_relative_dir(raw_dir)?;
        let default_name = if relative_dir.is_empty() {
            root.name
                .clone()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    std::path::Path::new(&root.path)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .map(str::to_string)
                })
                .unwrap_or_else(|| format!("Root {root_id}"))
        } else {
            relative_dir
                .rsplit('/')
                .next()
                .unwrap_or(&relative_dir)
                .to_string()
        };
        let name = requested_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&default_name)
            .to_string();
        let spec = FolderPlaylistSpec {
            root_id,
            relative_dir,
            recursive,
        };
        self.repository
            .create_folder(&name, description, &spec)
            .await?;
        self.publish_mutated(&name, "folder", PlaylistMutationAction::Created);
        Ok((name, spec))
    }

    /// 批量将某个曲库根目录的一级子文件夹固定为动态文件夹歌单（支持排除列表与自动去重）。
    ///
    /// # 参数
    /// - `root_id`：曲库根目录 ID
    /// - `exclude_dirs`：要排除的目录名列表（大小写不敏感，如 `Others`、`TrashSongs`）
    /// - `recursive`：是否递归包含子目录
    ///
    /// # 返回值
    /// - `MeloResult<BatchPinFoldersResult>`：本次新建与跳过的目录清单
    pub async fn batch_pin_top_folders(
        &self,
        root_id: i64,
        exclude_dirs: &[String],
        recursive: bool,
    ) -> MeloResult<BatchPinFoldersResult> {
        let browse = self.browse_folders(Some(root_id), Some(""), true).await?;
        if browse.current_root_id != Some(root_id) {
            return Err(MeloError::Message(format!(
                "library_root_not_found:{root_id}"
            )));
        }
        let excluded: HashSet<String> = exclude_dirs
            .iter()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();

        let mut created = Vec::new();
        let mut skipped = Vec::new();
        for folder in browse.subfolders {
            if folder.pinned_playlist_name.is_some()
                || excluded.contains(&folder.name.to_ascii_lowercase())
            {
                skipped.push(folder.name);
                continue;
            }
            let unique_name = self.allocate_unique_name(&folder.name).await?;
            let spec = FolderPlaylistSpec {
                root_id,
                relative_dir: folder.relative_dir,
                recursive,
            };
            self.repository
                .create_folder(&unique_name, None, &spec)
                .await?;
            self.publish_mutated(&unique_name, "folder", PlaylistMutationAction::Created);
            created.push(unique_name);
        }
        Ok(BatchPinFoldersResult { created, skipped })
    }

    /// 更新已有文件夹动态歌单的 `recursive` 开关（递归 / 仅当前层）。
    ///
    /// # 参数
    /// - `name`：文件夹歌单名
    /// - `recursive`：新的递归开关
    ///
    /// # 返回值
    /// - `MeloResult<FolderPlaylistSpec>`：更新后的规则
    pub async fn update_folder_recursive(
        &self,
        name: &str,
        recursive: bool,
    ) -> MeloResult<FolderPlaylistSpec> {
        let stored = self
            .repository
            .find_by_name(name)
            .await?
            .ok_or_else(|| MeloError::Message("playlist_not_found".to_string()))?;
        if stored.kind != "folder" {
            return Err(MeloError::Message("playlist_not_folder".to_string()));
        }
        let raw_key = stored
            .source_key
            .as_deref()
            .ok_or_else(|| MeloError::Message("invalid_folder_spec:missing".to_string()))?;
        let mut spec: FolderPlaylistSpec = serde_json::from_str(raw_key)
            .map_err(|err| MeloError::Message(format!("invalid_folder_spec:{err}")))?;
        spec.recursive = recursive;
        self.repository.update_folder_spec(name, &spec).await?;
        self.publish_mutated(name, "folder", PlaylistMutationAction::Synced);
        Ok(spec)
    }

    /// 将动态文件夹歌单（或智能歌单）当前曲目另存为一份独立可编辑的静态歌单快照。
    ///
    /// # 参数
    /// - `source_name`：源歌单名
    /// - `target_name`：目标静态歌单名（留空默认 `<source_name> (快照)`）
    ///
    /// # 返回值
    /// - `MeloResult<(String, usize)>`：新建静态歌单名与曲目数
    pub async fn snapshot_to_static(
        &self,
        source_name: &str,
        target_name: Option<&str>,
    ) -> MeloResult<(String, usize)> {
        if self.resolve_kind(source_name).await?.is_none() {
            return Err(MeloError::Message("playlist_not_found".to_string()));
        }
        let songs = self.preview(source_name).await?;
        let song_ids: Vec<i64> = songs.into_iter().map(|s| s.id).collect();
        let base_name = target_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("{source_name} (快照)"));
        let final_name = self.allocate_unique_name(&base_name).await?;
        let desc = format!("由「{source_name}」生成的静态歌单快照");
        self.repository
            .upsert_static_entries(&final_name, Some(&desc), &song_ids, false)
            .await?;
        self.publish_mutated(&final_name, "static", PlaylistMutationAction::Created);
        Ok((final_name, song_ids.len()))
    }

    /// 对歌单文本执行 Dry-Run 解析与曲库匹配预览（不写入数据库）。
    ///
    /// # 参数
    /// - `content`：歌单文件内容
    /// - `explicit_format`：可选显式格式
    /// - `file_name`：可选原始文件名
    /// - `options`：路径重映射选项
    ///
    /// # 返回值
    /// - `MeloResult<PlaylistImportPreviewResult>`：完整 Dry-Run 匹配预览
    pub async fn preview_import(
        &self,
        content: &str,
        explicit_format: Option<PlaylistFileFormat>,
        file_name: Option<&str>,
        options: &ImportMatchOptions,
    ) -> MeloResult<PlaylistImportPreviewResult> {
        let pool = connect(&self.settings).await?;
        let index = TrackMatchIndex::load(&pool).await?;
        index.preview_content(content, explicit_format, file_name, options)
    }

    /// 装载可复用的曲库匹配索引（供服务端目录批量导入复用，避免重复建索引）。
    pub async fn load_match_index(&self) -> MeloResult<TrackMatchIndex> {
        let pool = connect(&self.settings).await?;
        TrackMatchIndex::load(&pool).await
    }

    /// 提交导入结果并生成或更新静态歌单。
    ///
    /// # 参数
    /// - `name`：目标歌单名
    /// - `description`：可选描述
    /// - `song_ids`：已确认要导入的歌曲 ID 列表
    /// - `conflict_strategy`：重名策略（`rename` / `replace` / `skip`）
    ///
    /// # 返回值
    /// - `MeloResult<ImportCommitResult>`：导入提交结果
    pub async fn commit_import(
        &self,
        name: &str,
        description: Option<&str>,
        song_ids: &[i64],
        conflict_strategy: ImportConflictStrategy,
    ) -> MeloResult<ImportCommitResult> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(MeloError::Message("playlist_name_empty".to_string()));
        }
        let exists = self.resolve_kind(trimmed).await?.is_some();
        let (final_name, overwrite) = match (exists, conflict_strategy) {
            (false, _) => (trimmed.to_string(), false),
            (true, ImportConflictStrategy::Skip) => {
                return Ok(ImportCommitResult {
                    name: trimmed.to_string(),
                    imported_count: 0,
                    skipped: true,
                });
            }
            (true, ImportConflictStrategy::Replace) => (trimmed.to_string(), true),
            (true, ImportConflictStrategy::Rename) => {
                (self.allocate_unique_name(trimmed).await?, false)
            }
        };

        self.repository
            .upsert_static_entries(&final_name, description, song_ids, overwrite)
            .await?;
        self.publish_mutated(&final_name, "static", PlaylistMutationAction::Created);
        Ok(ImportCommitResult {
            name: final_name,
            imported_count: song_ids.len(),
            skipped: false,
        })
    }

    /// 导出任意类型歌单（`static` / `folder` / `smart` / `ephemeral`）为 5 种受支持格式之一。
    ///
    /// # 参数
    /// - `name`：歌单名
    /// - `format`：目标导出格式
    /// - `path_mode`：相对路径或绝对路径策略
    ///
    /// # 返回值
    /// - `MeloResult<ExportedPlaylistFile>`：导出文本与响应头元信息
    pub async fn export_playlist(
        &self,
        name: &str,
        format: PlaylistFileFormat,
        path_mode: ExportPathMode,
    ) -> MeloResult<ExportedPlaylistFile> {
        let kind = self
            .resolve_kind(name)
            .await?
            .ok_or_else(|| MeloError::Message("playlist_not_found".to_string()))?;
        let description = self
            .repository
            .find_by_name(name)
            .await?
            .and_then(|s| s.description);
        let preview_songs = self.preview(name).await?;
        let song_ids: Vec<i64> = preview_songs.into_iter().map(|s| s.id).collect();
        let records = self.repository.export_songs_by_ids(&song_ids).await?;
        let content = export_playlist_content(
            format,
            name,
            description.as_deref(),
            &kind,
            &records,
            path_mode,
        )?;
        let safe_stem: String = name
            .chars()
            .map(|c| match c {
                '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
                other => other,
            })
            .collect();
        let file_name = format!(
            "{}.{}",
            if safe_stem.trim().is_empty() {
                "playlist"
            } else {
                safe_stem.trim()
            },
            format.extension()
        );
        Ok(ExportedPlaylistFile {
            file_name,
            content_type: format.content_type(),
            content,
        })
    }

    /// 分配不冲突的歌单名称（若重名则依次尝试 `name (2)`、`name (3)`...）。
    async fn allocate_unique_name(&self, base: &str) -> MeloResult<String> {
        if self.resolve_kind(base).await?.is_none() {
            return Ok(base.to_string());
        }
        for idx in 2..=999 {
            let candidate = format!("{base} ({idx})");
            if self.resolve_kind(&candidate).await?.is_none() {
                return Ok(candidate);
            }
        }
        Err(MeloError::Message("playlist_conflict".to_string()))
    }
}
