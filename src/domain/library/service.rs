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
use crate::domain::library::organize::OrganizePreviewRow;
use crate::domain::library::repository::{
    ArtworkRefRecord, LibraryRepository, SongRecord, TrackContentRecord,
};
use crate::domain::plugin::PluginRegistry;
use crate::domain::plugin::hooks::OrganizeMatchInput;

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

    /// 预览 organize 结果（含冲突/跳过标记）。
    ///
    /// # 参数
    /// - `song_id`：可选歌曲 ID 过滤
    ///
    /// # 返回值
    /// - `MeloResult<Vec<OrganizePreviewRow>>`：预览结果
    pub async fn preview_organize(
        &self,
        song_id: Option<i64>,
    ) -> MeloResult<Vec<OrganizePreviewRow>> {
        // 仅当热加载配置指向同一数据库时采用，避免测试并行污染 MELO_CONFIG。
        let settings = match Settings::load() {
            Ok(loaded) if loaded.database.path == self.settings.database.path => loaded,
            _ => self.settings.clone(),
        };
        let candidates = self.repository.organize_candidates(song_id).await?;
        let mut rows = Vec::new();

        for candidate in candidates {
            // 优先走 Wasm organize_match；插件 trap 已被注册表隔离。
            let (rule_name, target_path) = if let Some(plugins) = &self.plugins {
                let input = OrganizeMatchInput {
                    song_id: candidate.song_id,
                    source_path: candidate.source_path.clone(),
                    title: candidate.title.clone(),
                    artist: candidate.artist.clone(),
                    static_playlists: candidate.static_playlists.clone(),
                };
                if let Some((plugin_name, output)) = plugins.call_organize_match(&input) {
                    let base = settings
                        .library
                        .organize
                        .base_dir
                        .clone()
                        .unwrap_or_else(|| ".".to_string());
                    let target_path = {
                        let raw = output.target_path;
                        let path = std::path::Path::new(&raw);
                        if path.is_absolute() {
                            raw
                        } else {
                            std::path::Path::new(&base)
                                .join(path)
                                .to_string_lossy()
                                .replace('\\', "/")
                        }
                    };
                    (format!("plugin:{plugin_name}"), target_path)
                } else {
                    let Some(rule) = crate::domain::library::organize::choose_rule(
                        &settings.library.organize.rules,
                        &candidate,
                    ) else {
                        continue;
                    };
                    let target_path = crate::domain::library::organize::render_target_path(
                        &settings, rule, &candidate,
                    )
                    .map_err(|err| MeloError::Message(err.to_string()))?;
                    (rule.name.clone(), target_path)
                }
            } else {
                let Some(rule) = crate::domain::library::organize::choose_rule(
                    &settings.library.organize.rules,
                    &candidate,
                ) else {
                    continue;
                };
                let target_path = crate::domain::library::organize::render_target_path(
                    &settings, rule, &candidate,
                )
                .map_err(|err| MeloError::Message(err.to_string()))?;
                (rule.name.clone(), target_path)
            };

            let source = std::path::Path::new(&candidate.source_path);
            let target = std::path::Path::new(&target_path);
            let source_missing = !source.exists();
            let same_path = crate::domain::library::organize::paths_equal(source, target);
            let target_exists = target.exists() && !same_path;
            rows.push(OrganizePreviewRow {
                song_id: candidate.song_id,
                rule_name,
                source_path: candidate.source_path,
                target_path,
                conflict: target_exists,
                skipped: source_missing || same_path,
            });
        }

        Ok(rows)
    }

    /// 执行 organize：逐文件移动，失败收集后继续；成功后更新 DB 并广播。
    ///
    /// # 参数
    /// - `song_id`：可选歌曲 ID 过滤
    /// - `rule`：可选规则名过滤
    ///
    /// # 返回值
    /// - `MeloResult<OrganizeApplyResult>`：成功/跳过/失败汇总
    pub async fn apply_organize(
        &self,
        song_id: Option<i64>,
        rule: Option<&str>,
    ) -> MeloResult<crate::domain::library::organize::OrganizeApplyResult> {
        use crate::domain::library::organize::{OrganizeApplyResult, OrganizeFailure};

        let mut rows = self.preview_organize(song_id).await?;
        if let Some(rule) = rule.map(str::trim).filter(|value| !value.is_empty()) {
            rows.retain(|row| row.rule_name == rule);
        }

        let mut applied = 0usize;
        let mut skipped = 0usize;
        let mut failed = Vec::new();

        for row in rows {
            if row.skipped {
                skipped += 1;
                continue;
            }
            if row.conflict {
                failed.push(OrganizeFailure {
                    song_id: row.song_id,
                    source_path: row.source_path,
                    target_path: row.target_path,
                    error: "target_exists".to_string(),
                });
                continue;
            }

            let source = std::path::Path::new(&row.source_path);
            let target = std::path::Path::new(&row.target_path);
            if let Err(err) = std::fs::create_dir_all(
                target.parent().unwrap_or_else(|| std::path::Path::new(".")),
            ) {
                failed.push(OrganizeFailure {
                    song_id: row.song_id,
                    source_path: row.source_path.clone(),
                    target_path: row.target_path.clone(),
                    error: format!("create_dir:{err}"),
                });
                continue;
            }

            if let Err(err) = std::fs::rename(source, target) {
                failed.push(OrganizeFailure {
                    song_id: row.song_id,
                    source_path: row.source_path.clone(),
                    target_path: row.target_path.clone(),
                    error: format!("rename:{err}"),
                });
                continue;
            }

            for (sidecar_source, sidecar_target) in
                crate::domain::library::organize::sidecar_targets(source, target)
            {
                if !sidecar_source.exists() {
                    continue;
                }
                if let Some(parent) = sidecar_target.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                if let Err(err) = std::fs::rename(&sidecar_source, &sidecar_target) {
                    // sidecar 失败不回滚主文件，但记入失败原因。
                    failed.push(OrganizeFailure {
                        song_id: row.song_id,
                        source_path: sidecar_source.to_string_lossy().replace('\\', "/"),
                        target_path: sidecar_target.to_string_lossy().replace('\\', "/"),
                        error: format!("sidecar_rename:{err}"),
                    });
                }
            }

            if let Err(err) = self
                .repository
                .record_organized_path(row.song_id, &row.target_path, &row.rule_name)
                .await
            {
                failed.push(OrganizeFailure {
                    song_id: row.song_id,
                    source_path: row.source_path.clone(),
                    target_path: row.target_path.clone(),
                    error: format!("db:{err}"),
                });
                continue;
            }

            applied += 1;
            self.publish(LibraryEvent::SongUpdated {
                song_id: row.song_id,
            });
        }

        Ok(OrganizeApplyResult {
            applied,
            skipped,
            failed,
        })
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
