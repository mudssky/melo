//! Repository Trait 隔离层：将领域服务与具体数据库驱动（当前 SQLite，预留 PostgreSQL）解耦。

use std::path::{Path, PathBuf};

use async_trait::async_trait;

use crate::core::error::MeloResult;
use crate::core::model::player::QueueItem;
use crate::domain::library::metadata::SongMetadata;
use crate::domain::library::play_history::PlayHistoryItem;
use crate::domain::library::repository::{
    AlbumSummaryRecord, ArtistSummaryRecord, ArtworkRefRecord, LibraryStatsRecord, SongRecord,
    TrackContentRecord,
};
use crate::domain::player::session_store::{PersistedPlayerSession, PlayerSessionIntegrity};
use crate::domain::playlist::query::SmartQuery;
use crate::domain::playlist::repository::{
    SmartSyncDiff, StaticPlaylistSummary, StoredPlaylist, StoredPlaylistSummary,
};

/// 媒体库持久化仓储 Trait。
#[async_trait]
pub trait LibraryStore: Send + Sync {
    /// 写入或更新歌曲元数据及封面引用。
    async fn upsert_song(
        &self,
        path: &Path,
        metadata: &SongMetadata,
        lyrics_source_path: Option<&str>,
        cover_path: Option<&Path>,
    ) -> MeloResult<i64>;

    /// 列出全部歌曲摘要。
    async fn list_songs(&self) -> MeloResult<Vec<SongRecord>>;

    /// 按文件路径顺序返回歌曲 ID。
    async fn song_ids_by_paths(&self, paths: &[PathBuf]) -> MeloResult<Vec<i64>>;

    /// 按歌曲 ID 顺序构造播放队列项。
    async fn queue_items_by_song_ids(&self, song_ids: &[i64]) -> MeloResult<Vec<QueueItem>>;

    /// 读取曲目详情快照记录。
    async fn track_content(&self, song_id: i64) -> MeloResult<Option<TrackContentRecord>>;

    /// 按 smart query 检索歌曲。
    async fn list_by_query(&self, query: &SmartQuery) -> MeloResult<Vec<SongRecord>>;

    /// 列出艺术家列表。
    async fn list_artists(&self) -> MeloResult<Vec<ArtistSummaryRecord>>;

    /// 列出专辑列表。
    async fn list_albums(&self) -> MeloResult<Vec<AlbumSummaryRecord>>;

    /// 获取曲库汇总统计。
    async fn library_stats(&self) -> MeloResult<LibraryStatsRecord>;

    /// 查询封面引用记录。
    async fn artwork_ref(
        &self,
        owner_kind: &str,
        owner_id: i64,
    ) -> MeloResult<Option<ArtworkRefRecord>>;
}

/// 歌单持久化仓储 Trait。
#[async_trait]
pub trait PlaylistStore: Send + Sync {
    /// 创建静态歌单。
    async fn create_static(&self, name: &str, description: Option<&str>) -> MeloResult<()>;

    /// 向歌单追加歌曲。
    async fn add_songs(&self, name: &str, song_ids: &[i64]) -> MeloResult<()>;

    /// 删除静态歌单。
    async fn delete_static(&self, name: &str) -> MeloResult<u64>;

    /// 重命名静态歌单。
    async fn rename_static(&self, old: &str, new: &str) -> MeloResult<()>;

    /// 从静态歌单移除歌曲。
    async fn remove_songs(&self, name: &str, song_ids: &[i64]) -> MeloResult<u64>;

    /// 按名称查找歌单。
    async fn find_by_name(&self, name: &str) -> MeloResult<Option<StoredPlaylist>>;

    /// 列出静态歌单摘要。
    async fn list_static(&self) -> MeloResult<Vec<StaticPlaylistSummary>>;

    /// 列出所有可见歌单摘要。
    async fn list_visible(&self) -> MeloResult<Vec<StoredPlaylistSummary>>;

    /// 预览歌单歌曲列表。
    async fn preview_static(&self, name: &str) -> MeloResult<Vec<SongRecord>>;

    /// 物化智能歌单成员。
    async fn materialize_smart_members(
        &self,
        name: &str,
        song_ids: &[i64],
    ) -> MeloResult<SmartSyncDiff>;
}

/// 播放历史持久化仓储 Trait。
#[async_trait]
pub trait PlayHistoryStore: Send + Sync {
    /// 记录或刷新播放历史。
    async fn touch_play(&self, song_id: i64, source: Option<&str>) -> MeloResult<()>;

    /// 列出最近播放记录。
    async fn list_recent(&self, limit: usize) -> MeloResult<Vec<PlayHistoryItem>>;
}

/// 播放器会话持久化仓储 Trait。
#[async_trait]
pub trait PlayerSessionStoreTrait: Send + Sync {
    /// 持久化会话快照。
    async fn save(&self, session: &PersistedPlayerSession) -> MeloResult<()>;

    /// 读取并清洗最近一次持久化会话。
    async fn load(&self) -> MeloResult<Option<PersistedPlayerSession>>;

    /// 校验会话完整性。
    async fn check_integrity(&self) -> MeloResult<PlayerSessionIntegrity>;
}
