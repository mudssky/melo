use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::{Arc, LazyLock};

// 固定数量的分片锁，不随曲库规模增长；同一路径的扫描提交和标签替换必须串行。
static PATH_LOCKS: LazyLock<[Arc<tokio::sync::Mutex<()>>; 256]> =
    LazyLock::new(|| std::array::from_fn(|_| Arc::new(tokio::sync::Mutex::new(()))));

use crate::core::config::settings::{MetadataSaveStrategy, Settings};
use crate::core::error::{MeloError, MeloResult};
use crate::core::model::player::QueueItem;
use crate::core::model::track_content::{ArtworkSummary, LyricLine, TrackContentSnapshot};
use crate::domain::events::{EventBus, LibraryEvent};
use crate::domain::library::lofty_reader::LoftyMetadataReader;
use crate::domain::library::lyrics::provider::fetch_from_enabled_providers;
use crate::domain::library::lyrics::{
    plain_lyrics_from_raw, resolve_timed_lines, timed_lines_to_json,
};
use crate::domain::library::metadata::{MetadataReader, NullMetadataReader};
use crate::domain::library::repository::{
    ArtworkRefRecord, LibraryRepository, MetadataOverlayPatch, SongRecord, TrackContentRecord,
};
use crate::domain::library::sidecar::{AssetSaveTarget, SaveSongAssetsInput, save_song_assets};

/// 歌曲歌词查询结果（raw + plain + timed）。
#[derive(Debug, Clone)]
pub struct SongLyricsView {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 原始歌词文本（完整保留 TTML / YRC / QRC / ESLRC / LRC 逐字与行级时间轴标签）。
    pub raw: Option<String>,
    /// 纯文本歌词（兼容展示）。
    pub plain: Option<String>,
    /// 时间轴歌词。
    pub timed: Vec<LyricLine>,
    /// 歌词来源类型。
    pub lyrics_source_kind: String,
    /// 歌词格式（如 `ttml` / `yrc` / `qrc` / `eslrc` / `lrc` / `txt`）。
    pub lyrics_format: Option<String>,
    /// 歌词来源路径（sidecar / overlay 时有值）。
    pub lyrics_source_path: Option<String>,
}

/// 按策略保存单曲基础元数据后的结果快照。
#[derive(Debug, Clone)]
pub struct SongTagsUpdateResult {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 生效后的标题。
    pub title: String,
    /// 生效后的艺人。
    pub artist: Option<String>,
    /// 生效后的专辑。
    pub album: Option<String>,
    /// 生效后的流派。
    pub genre: Option<String>,
    /// 生效后的曲目号。
    pub track_no: Option<u32>,
    /// 生效后的碟片号。
    pub disc_no: Option<u32>,
    /// 当前是否包含歌词。
    pub has_lyrics: bool,
    /// 当前歌词来源标识。
    pub lyrics_source_kind: String,
    /// 本次基础元数据实际落盘模式：`overlay` 或 `embedded`。
    pub storage_mode: String,
    /// 当策略为 `embedded` 且因只读曲库保护安全回落至本地覆盖层时为 `true`。
    pub used_overlay_fallback: bool,
}

/// 媒体库服务，负责目录扫描与数据查询。
#[derive(Clone)]
pub struct LibraryService {
    scanner: super::scanner::LibraryScanManager,
    settings: Settings,
    reader: Arc<dyn MetadataReader>,
    repository: LibraryRepository,
    /// 可选事件总线；未注入时关键写不广播。
    events: Option<EventBus>,
}

impl LibraryService {
    /// 锁住同一文件的索引提交及原子写回。
    pub(crate) async fn lock_path(
        &self,
        path: &Path,
    ) -> MeloResult<tokio::sync::OwnedMutexGuard<()>> {
        let canonical = tokio::fs::canonicalize(path)
            .await
            .map_err(|_| MeloError::AudioFileMissing)?;
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        canonical.hash(&mut hasher);
        Ok(PATH_LOCKS[hasher.finish() as usize % PATH_LOCKS.len()]
            .clone()
            .lock_owned()
            .await)
    }

    /// 统一校验路径写回权限（单目录 SQLite 状态优先，未归属路径回落运行态默认只读），并禁止向上路径穿越。
    pub async fn check_writable(&self, path: &Path) -> MeloResult<()> {
        if path
            .components()
            .any(|c| c == std::path::Component::ParentDir)
            || self.repository.resolve_path_read_only(path).await?
        {
            return Err(MeloError::LibraryReadOnly);
        }
        Ok(())
    }

    /// 创建新的媒体库服务。
    ///
    /// # 参数
    /// - `settings`：全局配置
    /// - `reader`：元数据读取器
    ///
    /// # 返回值
    /// - `Self`：媒体库服务
    pub fn new(settings: Settings, reader: Arc<dyn MetadataReader>) -> Self {
        let repository = LibraryRepository::new(settings.clone());
        Self {
            settings,
            scanner: Default::default(),
            reader,
            repository,
            events: None,
        }
    }

    /// 所有扫描入口共享同一任务槽。
    pub fn scanner(&self) -> &super::scanner::LibraryScanManager {
        &self.scanner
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

    /// 发布媒体库事件；未挂载总线时为 no-op。
    ///
    /// # 参数
    /// - `event`：媒体库事件
    ///
    /// # 返回值
    /// - 无
    fn publish(&self, event: LibraryEvent) {
        if let Some(events) = &self.events {
            events.publish_library(event);
        }
    }

    /// 创建默认使用 `Lofty` 的媒体库服务。
    ///
    /// # 参数
    /// - `settings`：全局配置
    ///
    /// # 返回值
    /// - `Self`：默认生产用媒体库服务
    pub fn with_lofty(settings: Settings) -> Self {
        Self::new(settings, Arc::new(LoftyMetadataReader))
    }

    /// 返回内部元数据读取器克隆（供增量扫描引擎复用）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Arc<dyn MetadataReader>`：元数据读取器
    pub fn metadata_reader(&self) -> Arc<dyn MetadataReader> {
        Arc::clone(&self.reader)
    }

    /// 返回关联的媒体库仓储对象。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `&LibraryRepository`：媒体库仓储
    pub fn repository(&self) -> &LibraryRepository {
        &self.repository
    }

    /// 广播媒体库领域事件（供扫描引擎在增量扫描完成后通知订阅者）。
    ///
    /// # 参数
    /// - `event`：领域事件
    ///
    /// # 返回值
    /// - 无
    pub fn emit_event(&self, event: LibraryEvent) {
        self.publish(event);
    }

    /// 返回当前媒体库服务绑定的全局配置引用。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `&Settings`：全局配置
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// 构造一个仅用于测试的服务。
    ///
    /// # 参数
    /// - `settings`：全局配置
    ///
    /// # 返回值
    /// - `Self`：测试用服务
    pub fn for_test(settings: Settings) -> Self {
        Self::new(settings, Arc::new(NullMetadataReader))
    }

    /// 扫描给定目录列表并写入数据库。
    ///
    /// # 参数
    /// - `roots`：待扫描目录列表
    ///
    /// # 返回值
    /// - `MeloResult<()>`：扫描结果
    pub async fn scan_paths(&self, roots: &[std::path::PathBuf]) -> MeloResult<()> {
        // 兼容显式文件列表；目录扫描复用后台扫描器的完整性检查，不做隐式清理。
        let mut directories = Vec::new();
        for root in roots {
            if root.is_file() {
                if crate::domain::open::formats::is_supported_audio_path(root)
                    && !super::assets::is_staging(root)
                {
                    self.ensure_song_id_for_path(root).await?;
                }
            } else {
                directories.push(root.clone());
            }
        }
        if !directories.is_empty() {
            let concurrency = self
                .repository
                .get_server_runtime_config()
                .await
                .map(|c| c.scan_concurrency)
                .unwrap_or(self.settings.library.scan_concurrency);
            let result = self
                .scanner
                .run_scan_and_wait(
                    self.clone(),
                    None,
                    directories,
                    super::scanner::ScanOptions {
                        mode: super::scanner::ScanMode::Full,
                        prune_missing: false,
                        concurrency,
                    },
                )
                .await?;
            result.ensure_success()?;
        }
        Ok(())
    }

    /// 确保给定路径已经被扫描并返回对应歌曲 ID。
    ///
    /// # 参数
    /// - `audio_paths`：待确保存在的音频路径列表
    /// - `prewarm_limit`：同步预热上限
    ///
    /// # 返回值
    /// - `MeloResult<Vec<i64>>`：对应歌曲 ID 列表
    pub async fn ensure_scanned_paths(
        &self,
        audio_paths: &[std::path::PathBuf],
        prewarm_limit: usize,
    ) -> MeloResult<Vec<i64>> {
        let split_at = prewarm_limit.min(audio_paths.len());
        if split_at > 0 {
            self.scan_paths(&audio_paths[..split_at]).await?;
        }
        if split_at < audio_paths.len() {
            self.scan_paths(&audio_paths[split_at..]).await?;
        }

        self.repository.song_ids_by_paths(audio_paths).await
    }

    /// 确保单个音频路径已经扫描入库，并返回对应歌曲 ID。
    ///
    /// 元数据读取可能阻塞（磁盘 I/O / 测试替身 sleep），放到 `spawn_blocking`
    /// 以免饿死 tokio worker，导致后台补扫在 suite 压力下假死。
    ///
    /// # 参数
    /// - `path`：音频文件路径
    ///
    /// # 返回值
    /// - `MeloResult<i64>`：对应歌曲 ID
    pub async fn ensure_song_id_for_path(&self, path: &std::path::Path) -> MeloResult<i64> {
        let _guard = self.lock_path(path).await?;
        self.reindex_locked(path).await
    }

    pub(crate) async fn reindex_locked(&self, path: &Path) -> MeloResult<i64> {
        let path_buf = path.to_path_buf();
        let reader = Arc::clone(&self.reader);
        let priority = self
            .repository
            .get_server_runtime_config()
            .await
            .map(|c| c.sidecar_priority)
            .unwrap_or(self.settings.library.sidecar_priority);
        let (metadata, lyrics, cover, fingerprint) = tokio::task::spawn_blocking(move || {
            crate::domain::library::assets::safe_file(&path_buf)?;
            let fingerprint = LibraryRepository::file_stats(&path_buf)?;
            let (metadata, lyrics, cover) =
                super::scanner::read_assets_with_priority(reader.as_ref(), &path_buf, priority)?;
            Ok::<_, MeloError>((metadata, lyrics, cover, fingerprint))
        })
        .await
        .map_err(|err| MeloError::Message(err.to_string()))??;
        let pool = crate::core::db::connection::connect(&self.settings).await?;
        self.repository
            .upsert_song_with_fingerprint(
                &pool,
                path,
                &metadata,
                lyrics.as_deref(),
                cover.as_deref(),
                fingerprint,
            )
            .await
    }

    /// 按歌曲 ID 顺序构造播放器队列项。
    ///
    /// # 参数
    /// - `song_ids`：歌曲 ID 列表
    ///
    /// # 返回值
    /// - `MeloResult<Vec<QueueItem>>`：播放器队列项列表
    pub async fn queue_items_for_song_ids(&self, song_ids: &[i64]) -> MeloResult<Vec<QueueItem>> {
        self.repository.queue_items_by_song_ids(song_ids).await
    }

    /// 列出库中的歌曲摘要。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<Vec<SongRecord>>`：歌曲列表
    pub async fn list_songs(&self) -> MeloResult<Vec<SongRecord>> {
        self.repository.list_songs().await
    }

    /// 查询某首歌的封面引用。
    ///
    /// # 参数
    /// - `song_id`：歌曲 ID
    ///
    /// # 返回值
    /// - `MeloResult<Option<ArtworkRefRecord>>`：封面引用记录
    pub async fn artwork_for_song(&self, song_id: i64) -> MeloResult<Option<ArtworkRefRecord>> {
        self.repository.artwork_for_song(song_id).await
    }

    /// 返回歌曲封面字节（full / thumb）。
    ///
    /// # 参数
    /// - `song_id`：歌曲 ID
    /// - `size`：`thumb` 或 `full`
    ///
    /// # 返回值
    /// - `MeloResult<Option<crate::domain::library::cover_cache::CoverBytes>>`：封面字节
    pub async fn artwork_bytes_for_song(
        &self,
        song_id: i64,
        size: &str,
    ) -> MeloResult<Option<crate::domain::library::cover_cache::CoverBytes>> {
        self.repository.artwork_bytes_for_song(song_id, size).await
    }

    /// 返回指定歌曲的低频内容快照。
    ///
    /// # 参数
    /// - `song_id`：歌曲 ID
    ///
    /// # 返回值
    /// - `MeloResult<TrackContentSnapshot>`：歌曲内容快照
    pub async fn track_content(&self, song_id: i64) -> MeloResult<TrackContentSnapshot> {
        let record = self
            .repository
            .track_content(song_id)
            .await?
            .ok_or(MeloError::SongNotFound(song_id))?;
        self.build_track_content_snapshot(record).await
    }

    /// 返回歌曲 plain + timed 歌词；本地缺失且开启在线时尝试 provider。
    ///
    /// # 参数
    /// - `song_id`：歌曲 ID
    ///
    /// # 返回值
    /// - `MeloResult<SongLyricsView>`：歌词视图
    pub async fn song_lyrics(&self, song_id: i64) -> MeloResult<SongLyricsView> {
        let mut record = self
            .repository
            .track_content(song_id)
            .await?
            .ok_or(MeloError::SongNotFound(song_id))?;

        let has_local = record
            .lyrics
            .as_ref()
            .is_some_and(|text| !text.trim().is_empty());

        if !has_local
            && let Some(fetched) = fetch_from_enabled_providers(
                &self.settings,
                record.artist.as_deref().unwrap_or(""),
                &record.title,
                record.duration_seconds,
            )
            .await?
        {
            let raw = fetched.preferred_raw_text();
            let timed = resolve_timed_lines(raw.as_deref(), None);
            let timed_json = if timed.is_empty() {
                None
            } else {
                timed_lines_to_json(&timed).ok()
            };
            let format = fetched.format();
            self.repository
                .update_song_lyrics(
                    song_id,
                    raw.clone(),
                    fetched.source_kind.as_str(),
                    Some(fetched.source_name.clone()),
                    Some(format.clone()),
                    timed_json.clone(),
                )
                .await?;

            record.lyrics = raw;
            record.lyrics_source_kind = fetched.source_kind.as_str().to_string();
            record.lyrics_format = Some(format);
            record.timed_lines_json = timed_json;
        }

        let timed =
            resolve_timed_lines(record.lyrics.as_deref(), record.timed_lines_json.as_deref());
        let plain = record.lyrics.as_ref().map(|raw| {
            let stripped = plain_lyrics_from_raw(raw);
            if stripped.is_empty() {
                raw.clone()
            } else {
                stripped
            }
        });

        let raw = record.lyrics.clone();
        Ok(SongLyricsView {
            song_id: record.song_id,
            raw,
            plain,
            timed,
            lyrics_source_kind: record.lyrics_source_kind,
            lyrics_format: record.lyrics_format,
            lyrics_source_path: record.lyrics_source_path,
        })
    }

    /// 刷新并返回指定歌曲的低频内容快照。
    ///
    /// # 参数
    /// - `song_id`：歌曲 ID
    ///
    /// # 返回值
    /// - `MeloResult<TrackContentSnapshot>`：刷新后的歌曲内容快照
    pub async fn refresh_track_content(&self, song_id: i64) -> MeloResult<TrackContentSnapshot> {
        let record = self
            .repository
            .track_content(song_id)
            .await?
            .ok_or(MeloError::SongNotFound(song_id))?;
        self.ensure_song_id_for_path(std::path::Path::new(&record.path))
            .await?;
        self.track_content(song_id).await
    }

    /// 将标签/封面/LRC 歌词原子写回音频文件本体，并同步刷新数据库索引与事件总线。
    ///
    /// # 参数
    /// - `song_id`：目标歌曲 ID
    /// - `patch`：待写回的内嵌标签补丁
    ///
    /// # 返回值
    /// - `MeloResult<crate::domain::library::metadata::SongMetadata>`：写回并校验后的最新元数据
    pub async fn update_embedded_tags(
        &self,
        song_id: i64,
        patch: &crate::domain::library::tag_writer::EmbeddedTagPatch,
    ) -> MeloResult<crate::domain::library::metadata::SongMetadata> {
        let record = self
            .repository
            .track_content(song_id)
            .await?
            .ok_or(MeloError::SongNotFound(song_id))?;
        let path = std::path::PathBuf::from(&record.path);
        let guard = self.lock_path(&path).await?;
        self.check_writable(&path).await?;
        let patch_for_write = patch.clone();
        let target = path.clone();
        // 即使 HTTP 请求被取消，阻塞线程也必须持锁到替换完成。
        let (verified, _guard) = tokio::task::spawn_blocking(move || {
            let metadata =
                super::tag_writer::write_embedded_tags_atomic(&target, &patch_for_write, false)?;
            Ok::<_, MeloError>((metadata, guard))
        })
        .await
        .map_err(|err| MeloError::Message(format!("tag_write_join_failed: {err}")))??;
        let written_meta = MetadataOverlayPatch {
            title: patch.title.clone(),
            artist: patch.artist.clone(),
            album: patch.album.clone(),
            genre: patch.genre.clone(),
            track_no: patch.track_no,
            disc_no: patch.disc_no,
        };
        if !written_meta.is_empty() {
            self.repository
                .clear_song_metadata_overlay_fields(song_id, &written_meta)
                .await?;
        }
        self.reindex_locked(&path).await?;
        self.publish(LibraryEvent::SongUpdated { song_id });
        Ok(verified)
    }

    /// 按保存策略更新歌曲基础元数据（支持快速 SQLite 本地覆盖层与原子写回音频本体，绝不改文件路径）。
    ///
    /// - 当策略为 `overlay`：直接毫秒级写入 SQLite `song_metadata_overlays` 并即时刷新曲库索引，不触碰原音频；
    /// - 当策略为 `embedded`：可写曲库下直接原子写回音频本体并清除已同步字段的旧覆盖层；
    ///   若曲库处于只读保护且 `allow_overlay_fallback == true`，自动安全回落至 `overlay`，绝不修改原文件。
    ///
    /// # 参数
    /// - `song_id`：目标歌曲 ID
    /// - `patch`：待保存的标签补丁（可选附带 `lyrics`）
    /// - `strategy_override`：可选单次策略覆盖；为空时读取持久化生效策略
    /// - `allow_overlay_fallback`：策略为 `embedded` 且曲库只读时是否自动回落本地覆盖层
    ///
    /// # 返回值
    /// - `MeloResult<SongTagsUpdateResult>`：落盘模式与更新后的元数据快照
    pub async fn update_song_tags_with_policy(
        &self,
        song_id: i64,
        patch: &crate::domain::library::tag_writer::EmbeddedTagPatch,
        strategy_override: Option<MetadataSaveStrategy>,
        allow_overlay_fallback: bool,
    ) -> MeloResult<SongTagsUpdateResult> {
        let record = self
            .repository
            .track_content(song_id)
            .await?
            .ok_or(MeloError::SongNotFound(song_id))?;

        let requested_strategy = match strategy_override {
            Some(s) => s,
            None => {
                self.repository
                    .get_edit_policy()
                    .await?
                    .metadata_save_strategy
            }
        };

        let audio_path = std::path::PathBuf::from(&record.path);
        let is_writable = self.check_writable(&audio_path).await.is_ok();
        let (effective_strategy, used_overlay_fallback) = match requested_strategy {
            MetadataSaveStrategy::Overlay => (MetadataSaveStrategy::Overlay, false),
            MetadataSaveStrategy::Embedded => {
                if is_writable {
                    (MetadataSaveStrategy::Embedded, false)
                } else if allow_overlay_fallback {
                    (MetadataSaveStrategy::Overlay, true)
                } else {
                    return Err(MeloError::LibraryReadOnly);
                }
            }
        };

        match effective_strategy {
            MetadataSaveStrategy::Embedded => {
                let verified = self.update_embedded_tags(song_id, patch).await?;
                Ok(SongTagsUpdateResult {
                    song_id,
                    title: verified.title,
                    artist: verified.artist,
                    album: verified.album,
                    genre: verified.genre,
                    track_no: verified.track_no,
                    disc_no: verified.disc_no,
                    has_lyrics: verified.lyrics.is_some(),
                    lyrics_source_kind: verified.lyrics_source_kind.as_str().to_string(),
                    storage_mode: MetadataSaveStrategy::Embedded.as_str().to_string(),
                    used_overlay_fallback: false,
                })
            }
            MetadataSaveStrategy::Overlay => {
                let meta_patch = MetadataOverlayPatch {
                    title: patch.title.clone(),
                    artist: patch.artist.clone(),
                    album: patch.album.clone(),
                    genre: patch.genre.clone(),
                    track_no: patch.track_no,
                    disc_no: patch.disc_no,
                };
                if !meta_patch.is_empty() {
                    self.repository
                        .apply_song_metadata_overlay(song_id, &meta_patch)
                        .await?;
                }
                if let Some(ref raw_lyrics) = patch.lyrics
                    && !raw_lyrics.trim().is_empty()
                {
                    let _ = save_song_assets(
                        self,
                        song_id,
                        SaveSongAssetsInput {
                            target: AssetSaveTarget::Overlay,
                            lyrics_target: Some(AssetSaveTarget::Overlay),
                            cover_target: None,
                            allow_overlay_fallback: true,
                            lyrics: Some(raw_lyrics.clone()),
                            lyrics_format: None,
                            cover_base64: None,
                            cover_mime: None,
                            cover_scope: Default::default(),
                        },
                    )
                    .await?;
                }
                self.publish(LibraryEvent::SongUpdated { song_id });

                let updated = self
                    .repository
                    .track_content(song_id)
                    .await?
                    .ok_or(MeloError::SongNotFound(song_id))?;
                Ok(SongTagsUpdateResult {
                    song_id,
                    title: updated.title,
                    artist: updated.artist,
                    album: updated.album,
                    genre: updated.genre,
                    track_no: updated.track_no,
                    disc_no: updated.disc_no,
                    has_lyrics: updated
                        .lyrics
                        .as_deref()
                        .is_some_and(|t| !t.trim().is_empty()),
                    lyrics_source_kind: updated.lyrics_source_kind,
                    storage_mode: MetadataSaveStrategy::Overlay.as_str().to_string(),
                    used_overlay_fallback,
                })
            }
        }
    }

    /// 将数据库歌曲详情记录转换为曲目内容快照。
    ///
    /// # 参数
    /// - `record`：歌曲详情记录
    ///
    /// # 返回值
    /// - `MeloResult<TrackContentSnapshot>`：构造后的曲目内容快照
    async fn build_track_content_snapshot(
        &self,
        record: TrackContentRecord,
    ) -> MeloResult<TrackContentSnapshot> {
        let artwork = Some(
            match self.repository.artwork_for_song(record.song_id).await? {
                Some(artwork) if artwork.source_kind == "sidecar" => ArtworkSummary {
                    terminal_summary: format!(
                        "封面来源：sidecar{}",
                        artwork
                            .source_path
                            .as_ref()
                            .map(|path| format!(" · {path}"))
                            .unwrap_or_default()
                    ),
                    source_kind: artwork.source_kind,
                    source_path: artwork.source_path,
                },
                Some(artwork) if artwork.source_kind == "embedded" => ArtworkSummary {
                    terminal_summary: "封面来自音频元数据".to_string(),
                    source_kind: artwork.source_kind,
                    source_path: None,
                },
                Some(artwork) => ArtworkSummary {
                    terminal_summary: format!("封面来源：{}", artwork.source_kind),
                    source_kind: artwork.source_kind,
                    source_path: artwork.source_path,
                },
                None => ArtworkSummary {
                    terminal_summary: "无封面".to_string(),
                    source_kind: "none".to_string(),
                    source_path: None,
                },
            },
        );
        let refresh_token = format!(
            "song-{}-{}-{}-{}",
            record.song_id, record.file_mtime, record.updated_at, record.lyrics_source_kind
        );

        Ok(TrackContentSnapshot {
            song_id: record.song_id,
            title: record.title,
            duration_seconds: record.duration_seconds,
            artwork,
            lyrics: resolve_timed_lines(
                record.lyrics.as_deref(),
                record.timed_lines_json.as_deref(),
            ),
            refresh_token,
        })
    }
}
