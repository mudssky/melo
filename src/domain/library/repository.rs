//! 媒体库 SQLite 仓储模块入口，组织各职责子模块与 `LibraryStore` trait 实现。

use std::path::{Path, PathBuf};

use async_trait::async_trait;

use crate::core::config::settings::Settings;
#[cfg(test)]
use crate::core::db::connection::connect;
use crate::core::db::traits::LibraryStore;
use crate::core::error::{MeloError, MeloResult};
use crate::core::model::player::QueueItem;
use crate::domain::library::metadata::SongMetadata;
use crate::domain::playlist::query::SmartQuery;

mod artwork;
mod browse;
mod models;
mod overlays;
mod queries;
mod roots;
mod runtime_config;
mod upsert;

pub(crate) use models::FileStats;
pub use models::{
    AlbumDetailRecord, AlbumSummaryRecord, ArtistDetailRecord, ArtistSummaryRecord,
    ArtworkRefRecord, LibraryRootRecord, LibraryStatsRecord, RootScanStatsUpdate, SongFingerprint,
    SongIdentityAnchor, SongPreferenceRecord, SongRecord, TrackContentRecord, ViewPreferenceRecord,
};
pub use overlays::{
    LibraryEditPolicy, MetadataOverlayPatch, SongMetadataOverlayRecord,
    UpdateLibraryEditPolicyInput,
};
pub use runtime_config::{
    ConfigValueSource, ServerRuntimeConfig, ServerRuntimePaths, UpdateServerRuntimeConfigInput,
};

fn db_error(err: impl std::fmt::Display) -> MeloError {
    MeloError::Message(err.to_string())
}

fn io_error(err: std::io::Error) -> MeloError {
    MeloError::Message(err.to_string())
}

/// 面向媒体库持久化的 `sqlx` SQLite 仓储。
#[derive(Clone)]
pub struct LibraryRepository {
    settings: Settings,
}

impl LibraryRepository {
    /// 创建新的仓储对象。
    ///
    /// # 参数
    /// - `settings`：全局配置
    ///
    /// # 返回值
    /// - `Self`：仓储对象
    pub fn new(settings: Settings) -> Self {
        Self { settings }
    }
}

#[async_trait]
impl LibraryStore for LibraryRepository {
    async fn upsert_song(
        &self,
        path: &Path,
        metadata: &SongMetadata,
        lyrics_source_path: Option<&str>,
        cover_path: Option<&Path>,
    ) -> MeloResult<i64> {
        Self::upsert_song(self, path, metadata, lyrics_source_path, cover_path).await
    }

    async fn list_songs(&self) -> MeloResult<Vec<SongRecord>> {
        Self::list_songs(self).await
    }

    async fn song_ids_by_paths(&self, paths: &[PathBuf]) -> MeloResult<Vec<i64>> {
        Self::song_ids_by_paths(self, paths).await
    }

    async fn queue_items_by_song_ids(&self, song_ids: &[i64]) -> MeloResult<Vec<QueueItem>> {
        Self::queue_items_by_song_ids(self, song_ids).await
    }

    async fn track_content(&self, song_id: i64) -> MeloResult<Option<TrackContentRecord>> {
        Self::track_content(self, song_id).await
    }

    async fn list_by_query(&self, query: &SmartQuery) -> MeloResult<Vec<SongRecord>> {
        Self::list_by_query(self, query).await
    }

    async fn list_artists(&self) -> MeloResult<Vec<ArtistSummaryRecord>> {
        Self::list_artists(self).await
    }

    async fn list_albums(&self) -> MeloResult<Vec<AlbumSummaryRecord>> {
        Self::list_albums(self).await
    }

    async fn library_stats(&self) -> MeloResult<LibraryStatsRecord> {
        Self::library_stats(self).await
    }

    async fn artwork_ref(
        &self,
        owner_kind: &str,
        owner_id: i64,
    ) -> MeloResult<Option<ArtworkRefRecord>> {
        Self::artwork_ref(self, owner_kind, owner_id).await
    }
}

#[cfg(test)]
mod tests;
