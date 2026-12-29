use std::sync::Arc;

use crate::core::config::settings::Settings;
use crate::core::error::{MeloError, MeloResult};
use crate::core::model::player::QueueItem;
use crate::core::model::track_content::{ArtworkSummary, LyricLine, TrackContentSnapshot};
use crate::domain::events::{EventBus, LibraryEvent};
use crate::domain::library::lofty_reader::LoftyMetadataReader;
use crate::domain::library::lyrics::provider::fetch_from_enabled_providers;
use crate::domain::library::lyrics::{
    plain_lyrics_from_raw, resolve_timed_lines, timed_lines_to_json,
};
use crate::domain::library::metadata::{LyricsSourceKind, MetadataReader, NullMetadataReader};
use crate::domain::library::repository::{
    ArtworkRefRecord, LibraryRepository, SongRecord, TrackContentRecord,
};
use crate::domain::plugin::PluginRegistry;

/// 歌曲歌词查询结果（plain + timed）。
#[derive(Debug, Clone)]
pub struct SongLyricsView {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 纯文本歌词（兼容展示）。
    pub plain: Option<String>,
    /// 时间轴歌词。
    pub timed: Vec<LyricLine>,
    /// 歌词来源类型。
    pub lyrics_source_kind: String,
}

/// 媒体库服务，负责目录扫描与数据查询。
#[derive(Clone)]
pub struct LibraryService {
    settings: Settings,
    reader: Arc<dyn MetadataReader>,
    repository: LibraryRepository,
    /// 可选事件总线；未注入时关键写不广播。
    events: Option<EventBus>,
    /// 可选 Wasm 插件注册表；未注入时 organize 仅走内置规则。
    plugins: Option<Arc<PluginRegistry>>,
}

impl LibraryService {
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
            reader,
            repository,
            events: None,
            plugins: None,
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

    /// 挂载 Wasm 插件注册表，使 organize 等路径可调用 hook。
    ///
    /// # 参数
    /// - `plugins`：共享插件注册表
    ///
    /// # 返回值
    /// - `Self`：挂载后的服务
    pub fn with_plugins(mut self, plugins: Arc<PluginRegistry>) -> Self {
        self.plugins = Some(plugins);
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
        let _ = &self.settings;

        for root in roots {
            let mut queued_count = 0usize;
            for entry in walkdir::WalkDir::new(root)
                .into_iter()
                .filter_map(Result::ok)
                .filter(|entry| entry.file_type().is_file())
            {
                let path = entry.path();
                if !crate::domain::open::formats::is_supported_audio_path(path) {
                    continue;
                }

                self.ensure_song_id_for_path(path).await?;
                queued_count += 1;
            }

            // 按 root 广播扫描完成，便于订阅方按来源刷新。
            self.publish(LibraryEvent::ScanCompleted {
                queued_count,
                source_label: root.to_string_lossy().into_owned(),
            });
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
        let path_buf = path.to_path_buf();
        let reader = Arc::clone(&self.reader);
        let mut metadata = tokio::task::spawn_blocking(move || reader.read(&path_buf))
            .await
            .map_err(|err| {
                MeloError::Message(format!("metadata reader task join failed: {err}"))
            })??;

        let mut lyrics_source_path = None;
        if let Some(resolved_lyrics) =
            crate::domain::library::assets::resolve_lyrics(path, &metadata)
        {
            metadata.lyrics = Some(resolved_lyrics.text);
            metadata.lyrics_source_kind = resolved_lyrics.source_kind;
            metadata.lyrics_format = Some(resolved_lyrics.format);
            lyrics_source_path = resolved_lyrics.source_path;
        } else {
            metadata.lyrics = None;
            metadata.lyrics_source_kind = LyricsSourceKind::None;
            metadata.lyrics_format = None;
        }

        let cover_path = crate::domain::library::assets::find_cover(path);
        self.repository
            .upsert_song(
                path,
                &metadata,
                lyrics_source_path.as_deref(),
                cover_path.as_deref(),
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
            .ok_or_else(|| MeloError::Message(format!("未找到歌曲: {song_id}")))?;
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
            .ok_or_else(|| MeloError::Message(format!("song_not_found:{song_id}")))?;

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

        Ok(SongLyricsView {
            song_id: record.song_id,
            plain,
            timed,
            lyrics_source_kind: record.lyrics_source_kind,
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
            .ok_or_else(|| MeloError::Message(format!("未找到歌曲: {song_id}")))?;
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
            .ok_or_else(|| MeloError::Message(format!("song_not_found:{song_id}")))?;
        let path = std::path::PathBuf::from(&record.path);
        let read_only = self.settings.library.read_only
            || self.repository.is_path_under_read_only_root(&path).await?;
        let patch_owned = patch.clone();
        let path_for_write = path.clone();

        let verified = tokio::task::spawn_blocking(move || {
            crate::domain::library::tag_writer::write_embedded_tags_atomic(
                &path_for_write,
                &patch_owned,
                read_only,
            )
        })
        .await
        .map_err(|err| MeloError::Message(format!("tag_write_join_failed: {err}")))??;

        self.repository
            .upsert_song(&path, &verified, None, None)
            .await?;
        self.publish(LibraryEvent::SongUpdated { song_id });
        Ok(verified)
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
