use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use opendal::{Operator, services};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::Row;
use utoipa::ToSchema;

use crate::core::config::paths;
use crate::core::config::settings::Settings;
use crate::core::db::connection::connect;
use crate::core::error::{MeloError, MeloResult};
use crate::domain::events::LibraryEvent;
use crate::domain::library::cover_cache::CoverCache;
use crate::domain::library::metadata::EmbeddedArtwork;
use crate::domain::library::repository::MetadataOverlayPatch;
use crate::domain::library::service::LibraryService;
use crate::domain::library::tag_writer::{EmbeddedTagPatch, write_embedded_tags_atomic};

/// 存入 `BlobStore` 的业务资产类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum BlobKind {
    /// 只读曲库覆写封面。
    ArtworkOverlay,
    /// 只读曲库覆写歌词。
    LyricsOverlay,
    /// 歌单自定义封面。
    PlaylistCover,
    /// 用户上传的自定义歌词字体（供 v2.4 衔接）。
    CustomFont,
}

impl BlobKind {
    /// 返回稳定数据库字符串标识。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ArtworkOverlay => "artwork_overlay",
            Self::LyricsOverlay => "lyrics_overlay",
            Self::PlaylistCover => "playlist_cover",
            Self::CustomFont => "custom_font",
        }
    }
}

/// 已索引的一条 Blob 元数据记录。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct BlobRecord {
    /// 自增 ID。
    pub id: i64,
    /// 内容 SHA-256 十六进制摘要（同时用作强 `ETag`）。
    pub sha256: String,
    /// 内容寻址存储键（`<sha256前2位>/<sha256>`）。
    pub storage_key: String,
    /// 业务资产类别。
    pub kind: String,
    /// 内容 MIME 类型。
    pub mime: String,
    /// 字节大小。
    pub size_bytes: u64,
    /// 创建时间（RFC3339）。
    pub created_at: String,
    /// 更新时间（RFC3339）。
    pub updated_at: String,
}

/// 单类别 Blob 占用统计。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct BlobKindUsage {
    /// 资产类别（`playlist_cover` / `artwork_overlay` / `lyrics_overlay` / `custom_font`）。
    pub kind: String,
    /// Blob 数量。
    pub count: u64,
    /// 占用字节数。
    pub bytes: u64,
}

/// 单个可重建缓存桶占用统计。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CacheBucketStats {
    /// 缓存目录绝对路径。
    pub dir: String,
    /// 当前文件数。
    pub file_count: u64,
    /// 当前占用字节数。
    pub total_bytes: u64,
    /// 配置的 LRU 容量上限字节数。
    pub max_bytes: u64,
}

/// 设置页「存储与缓存」分区总览响应：
/// 明确区分不可丢的应用真源资产（`data_dir/blobs`）与可重建缓存（`cache_dir`）。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct StorageOverview {
    /// Blob 存储后端类型（当前为 `fs`）。
    pub blob_backend: String,
    /// Blob 根目录绝对路径。
    pub blob_dir: String,
    /// 已索引 Blob 总数。
    pub total_blobs: u64,
    /// 已索引 Blob 总占用字节数。
    pub total_blob_bytes: u64,
    /// 当前无任何业务引用的孤儿 Blob 数量。
    pub orphan_blobs: u64,
    /// 孤儿 Blob 可回收字节数。
    pub orphan_blob_bytes: u64,
    /// 当前生效的只读曲库单曲覆盖层条数（封面 + 歌词）。
    pub active_overlay_entries: u64,
    /// 按资产类别拆分的 Blob 占用明细。
    pub by_kind: Vec<BlobKindUsage>,
    /// 封面缩略图与原图可重建缓存统计。
    pub cover_cache: CacheBucketStats,
    /// 服务端按需转码流式缓存统计。
    pub transcode_cache: CacheBucketStats,
}

/// 孤儿 Blob 清理结果。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct BlobGcResult {
    /// 本次清理删除的孤儿 Blob 数量。
    pub deleted_blobs: u64,
    /// 本次释放的磁盘字节数。
    pub freed_bytes: u64,
    /// 清理后剩余有效 Blob 数量。
    pub remaining_blobs: u64,
    /// 清理后剩余有效 Blob 总字节数。
    pub remaining_bytes: u64,
}

/// 一首存在本地覆盖层（基础元数据、封面和/或歌词）的曲目摘要。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SongOverlayItem {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 歌曲标题。
    pub title: String,
    /// 艺人名。
    pub artist: Option<String>,
    /// 音频文件路径。
    pub audio_path: String,
    /// 当前是否处于只读保护（只读时无法回写音频本体，需先关闭只读保护）。
    pub read_only: bool,
    /// 是否存在基础元数据本地覆盖层（标题/艺人/专辑/流派/曲目号/碟片号）。
    #[serde(default)]
    pub has_metadata_overlay: bool,
    /// 基础元数据覆盖层字段明细（供待同步预览展示）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata_overlay: Option<MetadataOverlayPatch>,
    /// 是否存在覆盖层歌词。
    pub has_lyrics_overlay: bool,
    /// 覆盖层歌词格式（如 `lrc` / `ttml`）。
    pub lyrics_format: Option<String>,
    /// 覆盖层歌词 Blob SHA-256。
    pub lyrics_blob_sha256: Option<String>,
    /// 是否存在覆盖层封面。
    pub has_artwork_overlay: bool,
    /// 覆盖层封面 Blob SHA-256。
    pub artwork_blob_sha256: Option<String>,
    /// 最近更新时间。
    pub updated_at: String,
}

/// 本地覆盖层列表响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SongOverlayListResponse {
    /// 存在覆盖层的曲目总数。
    pub total_songs: usize,
    /// 其中因只读保护暂时不可回写的曲目数。
    pub read_only_count: usize,
    /// 逐曲目覆盖层明细。
    pub items: Vec<SongOverlayItem>,
}

/// 批量将本地覆盖层回写进音频本体的请求入参。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct OverlayWritebackInput {
    /// 指定回写的歌曲 ID 列表；留空时处理全部可写曲目的覆盖层。
    #[serde(default)]
    pub song_ids: Option<Vec<i64>>,
    /// 回写并释放覆盖层后，是否顺手清理因此产生的孤儿 Blob（默认 `true`）。
    #[serde(default = "default_true")]
    pub gc_orphans: bool,
    /// 仅预览待写回清单，不修改任何音频文件或数据库（默认 `false`）。
    #[serde(default)]
    pub dry_run: bool,
}

fn default_true() -> bool {
    true
}

/// 单首歌曲覆盖层回写结果。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OverlayWritebackItemResult {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 歌曲标题。
    pub title: String,
    /// 状态：`written_back` / `would_write_back` / `skipped_read_only` / `error`。
    pub status: String,
    /// 是否回写了（或计划回写）基础元数据。
    #[serde(default)]
    pub wrote_metadata: bool,
    /// 是否回写了（或计划回写）歌词。
    pub wrote_lyrics: bool,
    /// 是否回写了（或计划回写）封面。
    pub wrote_artwork: bool,
    /// 附加说明或错误原因。
    pub message: Option<String>,
}

/// 批量回写本地覆盖层的汇总响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OverlayWritebackResult {
    /// 本次是否为 `--dry-run` 预览模式。
    #[serde(default)]
    pub dry_run: bool,
    /// 成功回写并释放覆盖层的曲目数（`dry_run` 时为计划可写回的曲目数）。
    pub written_songs: usize,
    /// 因只读保护跳过的曲目数。
    pub skipped_read_only: usize,
    /// 失败数。
    pub error_count: usize,
    /// 若开启自动清理，返回顺手回收的孤儿 Blob 数量。
    pub gc_deleted_blobs: u64,
    /// 若开启自动清理，返回顺手释放的字节数。
    pub gc_freed_bytes: u64,
    /// 逐曲目明细。
    pub items: Vec<OverlayWritebackItemResult>,
}

/// 基于 Apache `opendal`（默认本地 `services-fs`）的统一非音轨真源 `BlobStore` 服务。
#[derive(Clone)]
pub struct BlobStore {
    settings: Settings,
    root: PathBuf,
    backend: String,
}

impl BlobStore {
    /// 从全局配置构造 `BlobStore`。
    ///
    /// # 参数
    /// - `settings`：全局应用配置
    ///
    /// # 返回值
    /// - `Self`：Blob 存储服务实例
    pub fn from_settings(settings: &Settings) -> Self {
        let root = settings
            .library
            .blobs
            .path
            .as_ref()
            .map(|p| p.as_std_path().to_path_buf())
            .unwrap_or_else(|| paths::default_blobs_dir(settings.database.path.as_std_path()));
        let backend = settings.library.blobs.backend.trim().to_ascii_lowercase();
        let backend = if backend.is_empty() {
            "fs".to_string()
        } else {
            backend
        };
        Self {
            settings: settings.clone(),
            root,
            backend,
        }
    }

    /// 返回 Blob 本地根目录路径。
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// 构造 OpenDAL `Operator`（默认本地文件系统 `services-fs`）。
    fn build_operator(&self) -> MeloResult<Operator> {
        std::fs::create_dir_all(&self.root)
            .map_err(|err| MeloError::Message(format!("blob_root_init_failed: {err}")))?;
        let builder = services::Fs::default().root(&self.root.to_string_lossy());
        Operator::new(builder)
            .map_err(|err| MeloError::Message(format!("opendal_fs_init_failed: {err}")))
    }

    /// 计算内容的 SHA-256 十六进制摘要。
    pub fn sha256_hex(bytes: &[u8]) -> String {
        let mut hasher = Sha256::new();
        hasher.update(bytes);
        hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    /// 按规范构造内容寻址存储键：`<sha256前2位>/<sha256>`。
    pub fn storage_key_for_sha256(sha256: &str) -> String {
        let prefix = &sha256[..2.min(sha256.len())];
        format!("{prefix}/{sha256}")
    }

    /// 内容寻址写入一个 Blob（自动去重 + 临时键原子写入 + 登记 SQLite `blobs` 表）。
    ///
    /// # 参数
    /// - `kind`：业务资产类别
    /// - `mime`：内容 MIME 类型
    /// - `bytes`：原始二进制数据
    ///
    /// # 返回值
    /// - `MeloResult<BlobRecord>`：落盘后的 Blob 元数据记录
    pub async fn put_blob(
        &self,
        kind: BlobKind,
        mime: &str,
        bytes: &[u8],
    ) -> MeloResult<BlobRecord> {
        if bytes.is_empty() {
            return Err(MeloError::Message("empty_blob_payload".into()));
        }
        let sha256 = Self::sha256_hex(bytes);
        let storage_key = Self::storage_key_for_sha256(&sha256);
        let op = self.build_operator()?;

        let exists = op
            .exists(&storage_key)
            .await
            .map_err(|err| MeloError::Message(format!("blob_exists_failed: {err}")))?;
        if !exists {
            let tmp_key = format!(".tmp/{sha256}.{}", uuid::Uuid::new_v4().simple());
            op.write(&tmp_key, bytes.to_vec())
                .await
                .map_err(|err| MeloError::Message(format!("blob_write_failed: {err}")))?;
            if let Err(rename_err) = op.rename(&tmp_key, &storage_key).await {
                let _ = op.delete(&tmp_key).await;
                // 若并发写入刚把同 sha256 放好，则视为去重成功
                if !op.exists(&storage_key).await.unwrap_or(false) {
                    return Err(MeloError::Message(format!(
                        "blob_atomic_commit_failed: {rename_err}"
                    )));
                }
            }
        }

        let pool = connect(&self.settings).await?;
        let now = crate::core::db::now_text();
        let size_bytes = bytes.len() as i64;
        sqlx::query(
            "INSERT INTO blobs (sha256, storage_key, kind, mime, size_bytes, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(sha256) DO UPDATE SET
                 mime = excluded.mime,
                 updated_at = excluded.updated_at",
        )
        .bind(&sha256)
        .bind(&storage_key)
        .bind(kind.as_str())
        .bind(mime)
        .bind(size_bytes)
        .bind(&now)
        .bind(&now)
        .execute(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        self.get_blob_record(&sha256)
            .await?
            .ok_or_else(|| MeloError::Message("blob_record_missing_after_insert".into()))
    }

    /// 按 SHA-256 查询 Blob 元数据记录。
    pub async fn get_blob_record(&self, sha256: &str) -> MeloResult<Option<BlobRecord>> {
        let pool = connect(&self.settings).await?;
        let row = sqlx::query(
            "SELECT id, sha256, storage_key, kind, mime, size_bytes, created_at, updated_at
             FROM blobs
             WHERE sha256 = ?
             LIMIT 1",
        )
        .bind(sha256)
        .fetch_optional(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        row.map(|row| -> Result<BlobRecord, sqlx::Error> {
            Ok(BlobRecord {
                id: row.try_get("id")?,
                sha256: row.try_get("sha256")?,
                storage_key: row.try_get("storage_key")?,
                kind: row.try_get("kind")?,
                mime: row.try_get("mime")?,
                size_bytes: u64::try_from(row.try_get::<i64, _>("size_bytes")?).unwrap_or(0),
                created_at: row.try_get("created_at")?,
                updated_at: row.try_get("updated_at")?,
            })
        })
        .transpose()
        .map_err(|err| MeloError::Message(err.to_string()))
    }

    /// 按 SHA-256 读取 Blob 元数据与完整字节内容。
    ///
    /// # 参数
    /// - `sha256`：内容 SHA-256 摘要
    ///
    /// # 返回值
    /// - `MeloResult<Option<(BlobRecord, Vec<u8>)>>`：找到时返回元数据与字节
    pub async fn read_blob(&self, sha256: &str) -> MeloResult<Option<(BlobRecord, Vec<u8>)>> {
        let Some(record) = self.get_blob_record(sha256).await? else {
            return Ok(None);
        };
        let op = self.build_operator()?;
        if !op
            .exists(&record.storage_key)
            .await
            .map_err(|err| MeloError::Message(format!("blob_exists_failed: {err}")))?
        {
            return Ok(None);
        }
        let buf = op
            .read(&record.storage_key)
            .await
            .map_err(|err| MeloError::Message(format!("blob_read_failed: {err}")))?;
        Ok(Some((record, buf.to_vec())))
    }

    /// 记录或更新某首歌的本地覆盖层关联（`asset_kind`: `artwork` 或 `lyrics`）。
    pub async fn upsert_song_overlay(
        &self,
        song_id: i64,
        asset_kind: &str,
        blob_sha256: &str,
        lyrics_format: Option<&str>,
    ) -> MeloResult<()> {
        let pool = connect(&self.settings).await?;
        let now = crate::core::db::now_text();
        sqlx::query(
            "INSERT INTO song_asset_overlays (song_id, asset_kind, blob_sha256, lyrics_format, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT(song_id, asset_kind) DO UPDATE SET
                 blob_sha256 = excluded.blob_sha256,
                 lyrics_format = excluded.lyrics_format,
                 updated_at = excluded.updated_at",
        )
        .bind(song_id)
        .bind(asset_kind)
        .bind(blob_sha256)
        .bind(lyrics_format)
        .bind(&now)
        .bind(&now)
        .execute(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(())
    }

    /// 删除某首歌的全部或指定类别覆盖层关联记录（原 Blob 将由孤儿 GC 安全回收）。
    pub async fn clear_song_overlay(
        &self,
        song_id: i64,
        asset_kind: Option<&str>,
    ) -> MeloResult<()> {
        let pool = connect(&self.settings).await?;
        if let Some(kind) = asset_kind {
            sqlx::query("DELETE FROM song_asset_overlays WHERE song_id = ? AND asset_kind = ?")
                .bind(song_id)
                .bind(kind)
                .execute(&pool)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
        } else {
            sqlx::query("DELETE FROM song_asset_overlays WHERE song_id = ?")
                .bind(song_id)
                .execute(&pool)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
        }
        Ok(())
    }

    /// 汇总设置页「存储与缓存」双分区总览（不可丢 Blob 真源 vs 可重建 LRU 缓存）。
    ///
    /// # 参数
    /// - `transcode_cache_dir`：服务端转码缓存目录
    /// - `transcode_max_bytes`：转码缓存上限字节数
    ///
    /// # 返回值
    /// - `MeloResult<StorageOverview>`：存储与缓存总览
    pub async fn storage_overview(
        &self,
        transcode_cache_dir: &Path,
        transcode_max_bytes: u64,
    ) -> MeloResult<StorageOverview> {
        let pool = connect(&self.settings).await?;
        let blob_rows = sqlx::query("SELECT sha256, kind, size_bytes FROM blobs")
            .fetch_all(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        let referenced_rows = sqlx::query_scalar::<_, String>(
            "SELECT blob_sha256 FROM song_asset_overlays
             UNION
             SELECT cover_blob_sha256 FROM playlists WHERE cover_blob_sha256 IS NOT NULL AND cover_blob_sha256 != ''
             UNION
             SELECT blob_sha256 FROM custom_fonts",
        )
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
        let referenced: BTreeSet<String> = referenced_rows.into_iter().collect();

        let active_asset_overlays: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM song_asset_overlays")
                .fetch_one(&pool)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
        let active_metadata_overlays: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM song_metadata_overlays")
                .fetch_one(&pool)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
        let active_overlay_entries = active_asset_overlays.saturating_add(active_metadata_overlays);

        let mut total_blobs = 0u64;
        let mut total_blob_bytes = 0u64;
        let mut orphan_blobs = 0u64;
        let mut orphan_blob_bytes = 0u64;
        let mut by_kind_map: BTreeMap<String, (u64, u64)> = BTreeMap::new();

        for row in blob_rows {
            let sha256: String = row
                .try_get("sha256")
                .map_err(|e| MeloError::Message(e.to_string()))?;
            let kind: String = row
                .try_get("kind")
                .map_err(|e| MeloError::Message(e.to_string()))?;
            let size = u64::try_from(
                row.try_get::<i64, _>("size_bytes")
                    .map_err(|e| MeloError::Message(e.to_string()))?,
            )
            .unwrap_or(0);
            total_blobs += 1;
            total_blob_bytes = total_blob_bytes.saturating_add(size);
            let entry = by_kind_map.entry(kind).or_insert((0, 0));
            entry.0 += 1;
            entry.1 = entry.1.saturating_add(size);
            if !referenced.contains(&sha256) {
                orphan_blobs += 1;
                orphan_blob_bytes = orphan_blob_bytes.saturating_add(size);
            }
        }

        let by_kind = by_kind_map
            .into_iter()
            .map(|(kind, (count, bytes))| BlobKindUsage { kind, count, bytes })
            .collect();

        let cover_stats = CoverCache::from_settings(&self.settings).stats();
        let transcode_dir = transcode_cache_dir.to_path_buf();
        let (tc_files, tc_bytes) =
            tokio::task::spawn_blocking(move || scan_dir_usage(&transcode_dir))
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;

        Ok(StorageOverview {
            blob_backend: self.backend.clone(),
            blob_dir: self.root.to_string_lossy().into_owned(),
            total_blobs,
            total_blob_bytes,
            orphan_blobs,
            orphan_blob_bytes,
            active_overlay_entries: u64::try_from(active_overlay_entries).unwrap_or(0),
            by_kind,
            cover_cache: CacheBucketStats {
                dir: cover_stats.dir,
                file_count: cover_stats.file_count,
                total_bytes: cover_stats.total_bytes,
                max_bytes: cover_stats.max_bytes,
            },
            transcode_cache: CacheBucketStats {
                dir: transcode_cache_dir.to_string_lossy().into_owned(),
                file_count: tc_files,
                total_bytes: tc_bytes,
                max_bytes: transcode_max_bytes,
            },
        })
    }

    /// 安全回收无任何业务引用的孤儿 Blob（绝不触碰仍在引用中的歌单封面、覆盖层或自定义字体）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<BlobGcResult>`：清理统计
    pub async fn gc_orphan_blobs(&self) -> MeloResult<BlobGcResult> {
        let pool = connect(&self.settings).await?;
        let orphan_rows = sqlx::query(
            "SELECT b.sha256, b.storage_key, b.size_bytes
             FROM blobs b
             WHERE NOT EXISTS (
                 SELECT 1 FROM song_asset_overlays o WHERE o.blob_sha256 = b.sha256
             )
             AND NOT EXISTS (
                 SELECT 1 FROM playlists p WHERE p.cover_blob_sha256 = b.sha256
             )
             AND NOT EXISTS (
                 SELECT 1 FROM custom_fonts f WHERE f.blob_sha256 = b.sha256
             )",
        )
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        let op = self.build_operator()?;
        let mut deleted_blobs = 0u64;
        let mut freed_bytes = 0u64;

        for row in orphan_rows {
            let sha256: String = row
                .try_get("sha256")
                .map_err(|e| MeloError::Message(e.to_string()))?;
            let storage_key: String = row
                .try_get("storage_key")
                .map_err(|e| MeloError::Message(e.to_string()))?;
            let size = u64::try_from(
                row.try_get::<i64, _>("size_bytes")
                    .map_err(|e| MeloError::Message(e.to_string()))?,
            )
            .unwrap_or(0);

            if op.exists(&storage_key).await.unwrap_or(false) {
                op.delete(&storage_key)
                    .await
                    .map_err(|err| MeloError::Message(format!("blob_gc_delete_failed: {err}")))?;
            }
            sqlx::query("DELETE FROM blobs WHERE sha256 = ?")
                .bind(&sha256)
                .execute(&pool)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
            deleted_blobs += 1;
            freed_bytes = freed_bytes.saturating_add(size);
        }

        let remaining_row =
            sqlx::query("SELECT COUNT(*) AS cnt, COALESCE(SUM(size_bytes), 0) AS total FROM blobs")
                .fetch_one(&pool)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;

        let remaining_blobs = u64::try_from(
            remaining_row
                .try_get::<i64, _>("cnt")
                .map_err(|e| MeloError::Message(e.to_string()))?,
        )
        .unwrap_or(0);
        let remaining_bytes = u64::try_from(
            remaining_row
                .try_get::<i64, _>("total")
                .map_err(|e| MeloError::Message(e.to_string()))?,
        )
        .unwrap_or(0);

        Ok(BlobGcResult {
            deleted_blobs,
            freed_bytes,
            remaining_blobs,
            remaining_bytes,
        })
    }

    /// 列出所有生效中的只读曲库单曲覆盖层（按歌曲聚合封面与歌词覆写状态）。
    ///
    /// # 参数
    /// - `library`：媒体库服务（用于实时校验每首歌所在曲库是否仍为只读）
    ///
    /// # 返回值
    /// - `MeloResult<SongOverlayListResponse>`：覆盖层明细清单
    pub async fn list_active_overlays(
        &self,
        library: &LibraryService,
    ) -> MeloResult<SongOverlayListResponse> {
        let pool = connect(&self.settings).await?;
        let rows = sqlx::query(
            "SELECT o.song_id, o.asset_kind, o.blob_sha256, o.lyrics_format, o.updated_at,
                    s.title, a.name AS artist, s.path
             FROM song_asset_overlays o
             JOIN songs s ON s.id = o.song_id
             LEFT JOIN artists a ON a.id = s.artist_id
             ORDER BY o.updated_at DESC, o.song_id ASC",
        )
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        let mut grouped: BTreeMap<i64, SongOverlayItem> = BTreeMap::new();
        for row in rows {
            let song_id: i64 = row
                .try_get("song_id")
                .map_err(|e| MeloError::Message(e.to_string()))?;
            let asset_kind: String = row
                .try_get("asset_kind")
                .map_err(|e| MeloError::Message(e.to_string()))?;
            let sha256: String = row
                .try_get("blob_sha256")
                .map_err(|e| MeloError::Message(e.to_string()))?;
            let lyrics_format: Option<String> = row
                .try_get("lyrics_format")
                .map_err(|e| MeloError::Message(e.to_string()))?;
            let updated_at: String = row
                .try_get("updated_at")
                .map_err(|e| MeloError::Message(e.to_string()))?;
            let title: String = row
                .try_get("title")
                .map_err(|e| MeloError::Message(e.to_string()))?;
            let artist: Option<String> = row
                .try_get("artist")
                .map_err(|e| MeloError::Message(e.to_string()))?;
            let audio_path: String = row
                .try_get("path")
                .map_err(|e| MeloError::Message(e.to_string()))?;

            let entry = grouped.entry(song_id).or_insert_with(|| SongOverlayItem {
                song_id,
                title,
                artist,
                audio_path,
                read_only: false,
                has_metadata_overlay: false,
                metadata_overlay: None,
                has_lyrics_overlay: false,
                lyrics_format: None,
                lyrics_blob_sha256: None,
                has_artwork_overlay: false,
                artwork_blob_sha256: None,
                updated_at: updated_at.clone(),
            });
            if updated_at > entry.updated_at {
                entry.updated_at = updated_at;
            }
            if asset_kind == "lyrics" {
                entry.has_lyrics_overlay = true;
                entry.lyrics_format = lyrics_format;
                entry.lyrics_blob_sha256 = Some(sha256);
            } else if asset_kind == "artwork" {
                entry.has_artwork_overlay = true;
                entry.artwork_blob_sha256 = Some(sha256);
            }
        }

        // 合并基础元数据本地覆盖层记录，按 song_id 聚合成统一待同步清单。
        let meta_overlays = library.repository().list_song_metadata_overlays().await?;
        for meta in meta_overlays {
            let entry = grouped
                .entry(meta.song_id)
                .or_insert_with(|| SongOverlayItem {
                    song_id: meta.song_id,
                    title: meta.song_title.clone(),
                    artist: meta.song_artist.clone(),
                    audio_path: meta.audio_path.clone(),
                    read_only: false,
                    has_metadata_overlay: false,
                    metadata_overlay: None,
                    has_lyrics_overlay: false,
                    lyrics_format: None,
                    lyrics_blob_sha256: None,
                    has_artwork_overlay: false,
                    artwork_blob_sha256: None,
                    updated_at: meta.updated_at.clone(),
                });
            if meta.updated_at > entry.updated_at {
                entry.updated_at = meta.updated_at;
            }
            entry.has_metadata_overlay = true;
            entry.metadata_overlay = Some(meta.patch);
        }

        let mut items: Vec<SongOverlayItem> = grouped.into_values().collect();
        items.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| a.song_id.cmp(&b.song_id))
        });
        let mut read_only_count = 0usize;
        for item in &mut items {
            let is_ro = library
                .check_writable(Path::new(&item.audio_path))
                .await
                .is_err();
            item.read_only = is_ro;
            if is_ro {
                read_only_count += 1;
            }
        }

        Ok(SongOverlayListResponse {
            total_songs: items.len(),
            read_only_count,
            items,
        })
    }

    /// 解除只读或按需同步时，一键将本地覆盖层中的基础元数据/封面/歌词原子回写进音频本体，
    /// 并释放对应覆盖层记录（支持 `dry_run` 只读预览）。
    ///
    /// # 参数
    /// - `library`：媒体库服务
    /// - `input`：回写曲目过滤、是否预览及是否顺手 GC 孤儿 Blob
    ///
    /// # 返回值
    /// - `MeloResult<OverlayWritebackResult>`：回写汇总与逐曲目明细
    pub async fn writeback_overlays_into_audio(
        &self,
        library: &LibraryService,
        input: OverlayWritebackInput,
    ) -> MeloResult<OverlayWritebackResult> {
        let mut list = self.list_active_overlays(library).await?.items;
        if let Some(ref ids) = input.song_ids
            && !ids.is_empty()
        {
            let set: BTreeSet<i64> = ids.iter().copied().collect();
            list.retain(|item| set.contains(&item.song_id));
        }

        let mut written_songs = 0usize;
        let mut skipped_read_only = 0usize;
        let mut error_count = 0usize;
        let mut items = Vec::new();

        for item in list {
            if item.read_only {
                skipped_read_only += 1;
                items.push(OverlayWritebackItemResult {
                    song_id: item.song_id,
                    title: item.title,
                    status: "skipped_read_only".to_string(),
                    wrote_metadata: false,
                    wrote_lyrics: false,
                    wrote_artwork: false,
                    message: Some("所在曲库仍开启只读保护，请先关闭只读后再回写".to_string()),
                });
                continue;
            }

            if input.dry_run {
                let will_meta = item
                    .metadata_overlay
                    .as_ref()
                    .is_some_and(|p| !p.is_empty());
                let will_lyrics = item.has_lyrics_overlay;
                let will_artwork = item.has_artwork_overlay;
                if !will_meta && !will_lyrics && !will_artwork {
                    continue;
                }
                written_songs += 1;
                items.push(OverlayWritebackItemResult {
                    song_id: item.song_id,
                    title: item.title,
                    status: "would_write_back".to_string(),
                    wrote_metadata: will_meta,
                    wrote_lyrics: will_lyrics,
                    wrote_artwork: will_artwork,
                    message: Some("演练预览：未修改磁盘文件或数据库".to_string()),
                });
                continue;
            }

            let mut patch = EmbeddedTagPatch::default();
            let mut wrote_metadata = false;
            let mut wrote_lyrics = false;
            let mut wrote_artwork = false;

            if let Some(ref meta) = item.metadata_overlay
                && !meta.is_empty()
            {
                patch.title = meta.title.clone();
                patch.artist = meta.artist.clone();
                patch.album = meta.album.clone();
                patch.genre = meta.genre.clone();
                patch.track_no = meta.track_no;
                patch.disc_no = meta.disc_no;
                wrote_metadata = true;
            }

            if let Some(ref lyr_sha) = item.lyrics_blob_sha256 {
                match self.read_blob(lyr_sha).await {
                    Ok(Some((_, bytes))) => {
                        if let Ok(text) = String::from_utf8(bytes) {
                            patch.lyrics = Some(text);
                            wrote_lyrics = true;
                        }
                    }
                    Ok(None) => {}
                    Err(err) => {
                        error_count += 1;
                        items.push(OverlayWritebackItemResult {
                            song_id: item.song_id,
                            title: item.title,
                            status: "error".to_string(),
                            wrote_metadata: false,
                            wrote_lyrics: false,
                            wrote_artwork: false,
                            message: Some(format!("读取覆盖层歌词失败: {err}")),
                        });
                        continue;
                    }
                }
            }

            if let Some(ref art_sha) = item.artwork_blob_sha256 {
                match self.read_blob(art_sha).await {
                    Ok(Some((rec, bytes))) => {
                        patch.cover = Some(EmbeddedArtwork {
                            mime: Some(rec.mime),
                            bytes,
                        });
                        wrote_artwork = true;
                    }
                    Ok(None) => {}
                    Err(err) => {
                        error_count += 1;
                        items.push(OverlayWritebackItemResult {
                            song_id: item.song_id,
                            title: item.title,
                            status: "error".to_string(),
                            wrote_metadata: false,
                            wrote_lyrics: false,
                            wrote_artwork: false,
                            message: Some(format!("读取覆盖层封面失败: {err}")),
                        });
                        continue;
                    }
                }
            }

            if !wrote_metadata && !wrote_lyrics && !wrote_artwork {
                let _ = self.clear_song_overlay(item.song_id, None).await;
                let _ = library
                    .repository()
                    .clear_song_metadata_overlay(item.song_id)
                    .await;
                continue;
            }

            let audio_path = PathBuf::from(&item.audio_path);
            let guard = match library.lock_path(&audio_path).await {
                Ok(g) => g,
                Err(err) => {
                    error_count += 1;
                    items.push(OverlayWritebackItemResult {
                        song_id: item.song_id,
                        title: item.title,
                        status: "error".to_string(),
                        wrote_metadata: false,
                        wrote_lyrics: false,
                        wrote_artwork: false,
                        message: Some(err.to_string()),
                    });
                    continue;
                }
            };

            let target = audio_path.clone();
            let write_res = tokio::task::spawn_blocking(move || {
                let verified = write_embedded_tags_atomic(&target, &patch, false)?;
                Ok::<_, MeloError>((verified, guard))
            })
            .await;

            match write_res {
                Ok(Ok((_verified, _guard))) => {
                    // 先解除 SQLite 中的 overlay 锁定标记，再重新索引，让音频内嵌版本自然生效。
                    if wrote_metadata {
                        library
                            .repository()
                            .clear_song_metadata_overlay(item.song_id)
                            .await?;
                    }
                    let pool = connect(&self.settings).await?;
                    if wrote_lyrics {
                        sqlx::query(
                            "UPDATE songs SET lyrics_source_kind = 'embedded', lyrics_source_path = NULL
                             WHERE id = ? AND lyrics_source_kind = 'overlay'",
                        )
                        .bind(item.song_id)
                        .execute(&pool)
                        .await
                        .map_err(|err| MeloError::Message(err.to_string()))?;
                    }
                    if wrote_artwork {
                        sqlx::query(
                            "DELETE FROM artwork_refs
                             WHERE owner_kind = 'song' AND owner_id = ? AND source_kind = 'overlay'",
                        )
                        .bind(item.song_id)
                        .execute(&pool)
                        .await
                        .map_err(|err| MeloError::Message(err.to_string()))?;
                    }
                    if wrote_lyrics || wrote_artwork {
                        self.clear_song_overlay(item.song_id, None).await?;
                    }
                    library.reindex_locked(&audio_path).await?;
                    library.emit_event(LibraryEvent::SongUpdated {
                        song_id: item.song_id,
                    });

                    written_songs += 1;
                    items.push(OverlayWritebackItemResult {
                        song_id: item.song_id,
                        title: item.title,
                        status: "written_back".to_string(),
                        wrote_metadata,
                        wrote_lyrics,
                        wrote_artwork,
                        message: None,
                    });
                }
                Ok(Err(err)) => {
                    error_count += 1;
                    items.push(OverlayWritebackItemResult {
                        song_id: item.song_id,
                        title: item.title,
                        status: "error".to_string(),
                        wrote_metadata: false,
                        wrote_lyrics: false,
                        wrote_artwork: false,
                        message: Some(err.to_string()),
                    });
                }
                Err(join_err) => {
                    error_count += 1;
                    items.push(OverlayWritebackItemResult {
                        song_id: item.song_id,
                        title: item.title,
                        status: "error".to_string(),
                        wrote_metadata: false,
                        wrote_lyrics: false,
                        wrote_artwork: false,
                        message: Some(format!("writeback_join_failed: {join_err}")),
                    });
                }
            }
        }

        let (gc_deleted_blobs, gc_freed_bytes) =
            if !input.dry_run && input.gc_orphans && written_songs > 0 {
                let gc = self.gc_orphan_blobs().await?;
                (gc.deleted_blobs, gc.freed_bytes)
            } else {
                (0, 0)
            };

        Ok(OverlayWritebackResult {
            dry_run: input.dry_run,
            written_songs,
            skipped_read_only,
            error_count,
            gc_deleted_blobs,
            gc_freed_bytes,
            items,
        })
    }
}

/// 统计指定缓存目录的普通文件数与字节数（仅一层或递归安全遍历）。
fn scan_dir_usage(dir: &Path) -> (u64, u64) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return (0, 0);
    };
    let mut files = 0u64;
    let mut bytes = 0u64;
    for entry in entries.flatten() {
        if let Ok(meta) = entry.metadata()
            && meta.is_file()
        {
            files += 1;
            bytes = bytes.saturating_add(meta.len());
        }
    }
    (files, bytes)
}

#[cfg(test)]
mod tests;
