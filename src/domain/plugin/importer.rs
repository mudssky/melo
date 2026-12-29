use std::path::{Path, PathBuf};

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use utoipa::ToSchema;

use super::contracts::{
    LyricsSearchRequest, MetadataScrapeRequest, PluginTrack, StreamResolveRequest,
    StreamResolveResponse,
};
use super::error::{PluginError, PluginResult};
use super::http_bridge::PluginHttpBridge;
use super::registry::PluginRegistry;
use crate::core::config::settings::Settings;
use crate::domain::library::metadata::EmbeddedArtwork;
use crate::domain::library::repository::SongRecord;
use crate::domain::library::service::LibraryService;
use crate::domain::library::tag_writer::{EmbeddedTagPatch, write_embedded_tags_atomic};

/// 在线音频流单文件下载大小上限（256 MiB，足够覆盖 Hi-Res 24-bit/192kHz FLAC 单曲）。
const MAX_AUDIO_DOWNLOAD_BYTES: u64 = 256 * 1024 * 1024;
/// 专辑封面图片下载上限（16 MiB）。
const MAX_COVER_DOWNLOAD_BYTES: usize = 16 * 1024 * 1024;

/// 在线音源缓存结果（边下边播/缓存复用后可直接交给 `AudioEngineBackend` 播放）。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CachedPluginStream {
    /// 来源插件 ID。
    pub plugin_id: String,
    /// 插件曲目 ID。
    pub track_id: String,
    /// 本地缓存文件完整路径。
    pub cached_path: String,
    /// 音频格式扩展名。
    pub format: String,
    /// 是否命中已有缓存（免重复下载）。
    pub cache_hit: bool,
    /// 估算码率（kbps）。
    pub bitrate_kbps: Option<u32>,
    /// 采样率（Hz）。
    pub sample_rate: Option<u32>,
    /// 音质标签。
    pub quality: Option<String>,
}

/// 「一键收入本地曲库」请求载荷。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ImportPluginTrackRequest {
    /// 音源插件 ID。
    pub plugin_id: String,
    /// 待收入本地曲库的曲目基础信息（通常来自 `searchTracks` 或 `importPlaylist`）。
    pub track: PluginTrack,
    /// 期望下载音质（默认 `"highest"`）。
    #[serde(default)]
    pub preferred_quality: Option<String>,
    /// 可选指定刮削插件 ID（留空时自动尝试已加载的 `metadata` 插件）。
    #[serde(default)]
    pub metadata_plugin_id: Option<String>,
    /// 可选指定歌词插件 ID（留空时自动尝试已加载的 `lyrics` 插件）。
    #[serde(default)]
    pub lyrics_plugin_id: Option<String>,
    /// 可选目标根目录（留空则使用 `settings.plugins.import_target_dir` 或 `<config_dir>/downloads`）。
    #[serde(default)]
    pub target_dir: Option<String>,
}

/// 「一键收入本地曲库」结果。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ImportPluginTrackResponse {
    /// 落盘后的本地音频文件绝对路径。
    pub file_path: String,
    /// 是否成功内嵌了带时间轴的 LRC 或纯文本歌词。
    pub embedded_lyrics: bool,
    /// 是否成功内嵌了专辑封面图。
    pub embedded_cover: bool,
    /// 扫描入库后的歌曲记录（含新分配的 `song_id`）。
    pub song: SongRecord,
}

/// 在线流缓存与「一键收入本地曲库」协调器。
pub struct PluginMediaManager {
    registry: PluginRegistry,
    settings: Settings,
}

impl PluginMediaManager {
    /// 创建插件媒体缓存与入库管理器。
    ///
    /// # 参数
    /// - `registry`：共享插件注册表
    /// - `settings`：全局配置
    ///
    /// # 返回值
    /// - `Self`：媒体管理器实例
    pub fn new(registry: PluginRegistry, settings: Settings) -> Self {
        Self { registry, settings }
    }

    /// 解析插件音频流并缓存到本地缓存目录（原子 `.part` 落盘，命中缓存直接复用）。
    ///
    /// # 参数
    /// - `plugin_id`：音源插件 ID
    /// - `req`：流解析请求（含 `track_id` 与期望音质）
    ///
    /// # 返回值
    /// - `PluginResult<CachedPluginStream>`：本地可播放缓存路径与流规格
    pub async fn cache_stream(
        &self,
        plugin_id: &str,
        req: &StreamResolveRequest,
    ) -> PluginResult<CachedPluginStream> {
        let resolved = self.registry.resolve_stream(plugin_id, req).await?;
        let bridge = self.registry.http_bridge_for(plugin_id)?;
        let cache_dir = self.resolve_stream_cache_dir(plugin_id);
        tokio::fs::create_dir_all(&cache_dir).await?;

        let ext = sanitize_audio_extension(&resolved.format);
        let cache_key = compute_cache_key(
            plugin_id,
            &req.track_id,
            req.preferred_quality.as_deref().unwrap_or("default"),
            &resolved.url,
        );
        let final_path = cache_dir.join(format!("{cache_key}.{ext}"));

        if final_path.is_file() {
            return Ok(CachedPluginStream {
                plugin_id: plugin_id.to_string(),
                track_id: req.track_id.clone(),
                cached_path: final_path.to_string_lossy().into_owned(),
                format: ext,
                cache_hit: true,
                bitrate_kbps: resolved.bitrate_kbps,
                sample_rate: resolved.sample_rate,
                quality: resolved.quality,
            });
        }

        download_stream_atomic(&bridge, &resolved, &final_path).await?;
        Ok(CachedPluginStream {
            plugin_id: plugin_id.to_string(),
            track_id: req.track_id.clone(),
            cached_path: final_path.to_string_lossy().into_owned(),
            format: ext,
            cache_hit: false,
            bitrate_kbps: resolved.bitrate_kbps,
            sample_rate: resolved.sample_rate,
            quality: resolved.quality,
        })
    }

    /// **一键收入本地曲库**：下载最高可用原音质音频 → 联动元数据/封面/LRC 歌词插件 →
    /// 调用 `lofty` 原子写回内嵌标签/封面/歌词 → 落盘至曲库目录 → 触发 `LibraryService` 入库索引。
    ///
    /// # 参数
    /// - `req`：一键入库请求
    /// - `library`：本地媒体库服务（用于扫描入库）
    ///
    /// # 返回值
    /// - `PluginResult<ImportPluginTrackResponse>`：落盘文件路径、内嵌状态与入库后的 `SongRecord`
    pub async fn import_to_library(
        &self,
        req: &ImportPluginTrackRequest,
        library: &LibraryService,
    ) -> PluginResult<ImportPluginTrackResponse> {
        if self.settings.library.read_only {
            return Err(PluginError::Permission(
                "library.read_only is enabled; importing and writing audio files is blocked"
                    .to_string(),
            ));
        }

        // 1. 解析最高可用原音质流地址
        let stream_req = StreamResolveRequest {
            track_id: req.track.id.clone(),
            preferred_quality: req
                .preferred_quality
                .clone()
                .or_else(|| Some("highest".to_string())),
        };
        let resolved = self
            .registry
            .resolve_stream(&req.plugin_id, &stream_req)
            .await?;
        let source_bridge = self.registry.http_bridge_for(&req.plugin_id)?;

        // 2. 联动可选元数据/封面刮削插件（失败不阻断核心音频入库）
        let scraped = self
            .registry
            .scrape_metadata(
                req.metadata_plugin_id.as_deref(),
                &MetadataScrapeRequest {
                    title: req.track.title.clone(),
                    artist: non_empty(&req.track.artist),
                    album: non_empty(&req.track.album),
                    file_name_hint: None,
                },
            )
            .await
            .ok()
            .and_then(|resp| resp.candidates.into_iter().next());

        // 3. 联动可选歌词插件（优先带时间轴 LRC）
        let fetched_lyrics = self
            .registry
            .search_lyrics(
                req.lyrics_plugin_id.as_deref(),
                &LyricsSearchRequest {
                    title: req.track.title.clone(),
                    artist: non_empty(&req.track.artist),
                    album: non_empty(&req.track.album),
                    duration_seconds: req.track.duration_seconds,
                },
            )
            .await
            .ok()
            .and_then(|resp| {
                resp.candidates
                    .into_iter()
                    .find_map(|c| c.synced_lyrics.or(c.plain_lyrics))
            });

        // 4. 合并最终元数据字段
        let final_title = scraped
            .as_ref()
            .and_then(|m| m.title.clone())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| req.track.title.clone());
        let final_artist = scraped
            .as_ref()
            .and_then(|m| m.artist.clone())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                if req.track.artist.trim().is_empty() {
                    "Unknown Artist".to_string()
                } else {
                    req.track.artist.clone()
                }
            });
        let final_album = scraped
            .as_ref()
            .and_then(|m| m.album.clone())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                if req.track.album.trim().is_empty() {
                    "Singles".to_string()
                } else {
                    req.track.album.clone()
                }
            });
        let final_genre = scraped
            .as_ref()
            .and_then(|m| m.genre.clone())
            .or_else(|| req.track.genre.clone());
        let final_track_no = scraped
            .as_ref()
            .and_then(|m| m.track_number)
            .or(req.track.track_number);
        let final_disc_no = scraped.as_ref().and_then(|m| m.disc_number);
        let final_lyrics = fetched_lyrics
            .or_else(|| scraped.as_ref().and_then(|m| m.lyrics_lrc.clone()))
            .filter(|s| !s.trim().is_empty());

        // 5. 下载封面图片（遵循对应插件的域名白名单）
        let cover_source = scraped
            .as_ref()
            .and_then(|m| {
                m.cover_url.as_ref().map(|url| {
                    (
                        url.clone(),
                        m.plugin_id.clone().unwrap_or_else(|| req.plugin_id.clone()),
                    )
                })
            })
            .or_else(|| {
                req.track
                    .cover_url
                    .as_ref()
                    .map(|url| (url.clone(), req.plugin_id.clone()))
            });
        let embedded_cover_art = if let Some((cover_url, cover_plugin_id)) = cover_source {
            if let Ok(cover_bridge) = self.registry.http_bridge_for(&cover_plugin_id) {
                download_cover_artwork(&cover_bridge, &cover_url).await.ok()
            } else {
                None
            }
        } else {
            None
        };

        // 6. 构造安全目标文件路径并下载到同目录临时文件
        let target_root = self.resolve_import_target_dir(req.target_dir.as_deref());
        let ext = sanitize_audio_extension(&resolved.format);
        let album_dir = target_root
            .join(sanitize_path_segment(&final_artist))
            .join(sanitize_path_segment(&final_album));
        tokio::fs::create_dir_all(&album_dir).await?;

        let file_stem = match final_track_no {
            Some(no) if no > 0 => format!("{no:02} - {}", sanitize_path_segment(&final_title)),
            _ => sanitize_path_segment(&final_title),
        };
        let final_path = choose_non_colliding_path(&album_dir, &file_stem, &ext);
        let staging_path = album_dir.join(format!(
            ".{}.{}.import.{}",
            file_stem,
            uuid::Uuid::new_v4().simple(),
            ext
        ));

        download_stream_atomic(&source_bridge, &resolved, &staging_path).await?;

        // 7. 使用 lofty 原子写回内嵌标签、专辑封面与 LRC 歌词（并自动回读校验）
        let patch = EmbeddedTagPatch {
            title: Some(final_title),
            artist: Some(final_artist),
            album: Some(final_album),
            genre: final_genre,
            track_no: final_track_no,
            disc_no: final_disc_no,
            lyrics: final_lyrics.clone(),
            cover: embedded_cover_art.clone(),
        };
        let staging_for_write = staging_path.clone();
        let write_result = tokio::task::spawn_blocking(move || {
            write_embedded_tags_atomic(&staging_for_write, &patch, false)
        })
        .await
        .map_err(|err| PluginError::Io(format!("tag_write_task_join_failed: {err}")))?;

        if let Err(err) = write_result {
            let _ = tokio::fs::remove_file(&staging_path).await;
            return Err(PluginError::Io(format!(
                "embed_tags_before_import_failed: {err}"
            )));
        }

        // 8. 原子落盘至曲库目标位置，并触发 LibraryService 入库索引
        if let Err(err) = tokio::fs::rename(&staging_path, &final_path).await {
            let _ = tokio::fs::remove_file(&staging_path).await;
            return Err(PluginError::Io(format!(
                "commit_imported_audio_failed: {err}"
            )));
        }

        let final_path_str = final_path.to_string_lossy().into_owned();
        let song_id = library
            .ensure_song_id_for_path(&final_path)
            .await
            .map_err(|err| {
                PluginError::Io(format!("library_index_imported_track_failed: {err}"))
            })?;

        let song = library
            .list_songs()
            .await
            .map_err(|err| PluginError::Io(format!("query_imported_song_failed: {err}")))?
            .into_iter()
            .find(|s| s.id == song_id)
            .ok_or_else(|| {
                PluginError::Io(format!(
                    "imported audio file was not indexed in library: {final_path_str}"
                ))
            })?;

        Ok(ImportPluginTrackResponse {
            file_path: final_path_str,
            embedded_lyrics: final_lyrics.is_some(),
            embedded_cover: embedded_cover_art.is_some(),
            song,
        })
    }

    /// 解析在线流缓存目录路径。
    ///
    /// # 参数
    /// - `plugin_id`：插件 ID
    ///
    /// # 返回值
    /// - `PathBuf`：该插件的流缓存目录
    fn resolve_stream_cache_dir(&self, plugin_id: &str) -> PathBuf {
        let base = PathBuf::from(&self.settings.plugins.stream_cache_dir);
        let root = if base.is_absolute() {
            base
        } else {
            self.settings.config_base_dir().join(base)
        };
        root.join(sanitize_path_segment(plugin_id))
    }

    /// 解析一键入库的目标曲库根目录。
    ///
    /// # 参数
    /// - `override_dir`：调用方显式指定的目录
    ///
    /// # 返回值
    /// - `PathBuf`：解析后的绝对目标根目录
    fn resolve_import_target_dir(&self, override_dir: Option<&str>) -> PathBuf {
        let configured = override_dir
            .filter(|s| !s.trim().is_empty())
            .or(self.settings.plugins.import_target_dir.as_deref())
            .unwrap_or("downloads");
        let path = PathBuf::from(configured);
        if path.is_absolute() {
            path
        } else {
            self.settings.config_base_dir().join(path)
        }
    }
}

/// 将受控音频流以临时 `.part` 文件流式下载后原子重命名到目标路径。
///
/// # 参数
/// - `bridge`：绑定插件白名单的受控 HTTP 桥接器
/// - `resolved`：插件解析出的音频流描述
/// - `dest_path`：最终落盘路径
///
/// # 返回值
/// - `PluginResult<u64>`：写入总字节数
async fn download_stream_atomic(
    bridge: &PluginHttpBridge,
    resolved: &StreamResolveResponse,
    dest_path: &Path,
) -> PluginResult<u64> {
    let resp = bridge
        .open_allowed_stream(&resolved.url, &resolved.headers)
        .await?;

    if let Some(len) = resp.content_length()
        && len > MAX_AUDIO_DOWNLOAD_BYTES
    {
        return Err(PluginError::Http(format!(
            "audio stream size {len} exceeds limit {MAX_AUDIO_DOWNLOAD_BYTES}"
        )));
    }

    let parent = dest_path.parent().unwrap_or_else(|| Path::new("."));
    tokio::fs::create_dir_all(parent).await?;
    let part_path = parent.join(format!(
        ".{}.{}.part",
        dest_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("stream"),
        uuid::Uuid::new_v4().simple()
    ));

    let mut file = tokio::fs::File::create(&part_path).await?;
    let mut stream = resp.bytes_stream();
    let mut total: u64 = 0;

    while let Some(chunk_res) = stream.next().await {
        let chunk = match chunk_res {
            Ok(c) => c,
            Err(err) => {
                let _ = tokio::fs::remove_file(&part_path).await;
                return Err(PluginError::Http(format!("download stream failed: {err}")));
            }
        };
        total = total.saturating_add(chunk.len() as u64);
        if total > MAX_AUDIO_DOWNLOAD_BYTES {
            let _ = tokio::fs::remove_file(&part_path).await;
            return Err(PluginError::Http(format!(
                "audio stream exceeded max limit {MAX_AUDIO_DOWNLOAD_BYTES} bytes"
            )));
        }
        if let Err(err) = file.write_all(&chunk).await {
            let _ = tokio::fs::remove_file(&part_path).await;
            return Err(PluginError::Io(format!("write cache chunk failed: {err}")));
        }
    }

    file.flush().await?;
    drop(file);

    if total == 0 {
        let _ = tokio::fs::remove_file(&part_path).await;
        return Err(PluginError::Http(
            "downloaded audio stream is empty".to_string(),
        ));
    }

    tokio::fs::rename(&part_path, dest_path).await?;
    Ok(total)
}

/// 下载并封装内嵌专辑封面字节。
///
/// # 参数
/// - `bridge`：绑定对应插件白名单的受控 HTTP 桥接器
/// - `cover_url`：封面图片 URL
///
/// # 返回值
/// - `PluginResult<EmbeddedArtwork>`：可供 `lofty` 内嵌的封面数据
async fn download_cover_artwork(
    bridge: &PluginHttpBridge,
    cover_url: &str,
) -> PluginResult<EmbeddedArtwork> {
    let resp = bridge
        .open_allowed_stream(cover_url, &Default::default())
        .await?;
    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.split(';').next().unwrap_or(s).trim().to_ascii_lowercase())
        .unwrap_or_else(|| "image/jpeg".to_string());

    let mut stream = resp.bytes_stream();
    let mut data = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk =
            chunk.map_err(|err| PluginError::Http(format!("cover download failed: {err}")))?;
        if data.len().saturating_add(chunk.len()) > MAX_COVER_DOWNLOAD_BYTES {
            return Err(PluginError::Http(
                "cover artwork exceeds size limit".to_string(),
            ));
        }
        data.extend_from_slice(&chunk);
    }
    if data.is_empty() {
        return Err(PluginError::Http(
            "cover artwork response is empty".to_string(),
        ));
    }

    Ok(EmbeddedArtwork {
        mime: Some(content_type),
        bytes: data,
    })
}

/// 计算在线流缓存键（SHA-256 前 24 字节十六进制）。
///
/// # 参数
/// - `plugin_id`：插件 ID
/// - `track_id`：曲目 ID
/// - `quality`：音质标识
/// - `url`：音频流 URL
///
/// # 返回值
/// - `String`：稳定缓存键
fn compute_cache_key(plugin_id: &str, track_id: &str, quality: &str, url: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(plugin_id.as_bytes());
    hasher.update(b":");
    hasher.update(track_id.as_bytes());
    hasher.update(b":");
    hasher.update(quality.as_bytes());
    hasher.update(b":");
    hasher.update(url.as_bytes());
    let digest = hasher.finalize();
    digest.iter().take(16).map(|b| format!("{b:02x}")).collect()
}

/// 清洗并白名单校验音频文件扩展名，防止路径注入。
///
/// # 参数
/// - `raw_ext`：插件上报的格式字符串
///
/// # 返回值
/// - `String`：安全的扩展名（默认 `"mp3"`）
fn sanitize_audio_extension(raw_ext: &str) -> String {
    let clean = raw_ext.trim().trim_start_matches('.').to_ascii_lowercase();
    match clean.as_str() {
        "flac" | "mp3" | "m4a" | "ogg" | "opus" | "wav" | "aiff" | "alac" | "aac" => clean,
        _ => "mp3".to_string(),
    }
}

/// 清洗目录/文件名片段，剔除路径分隔符、控制字符与非法字符。
///
/// # 参数
/// - `raw`：原始名称（艺人/专辑/标题）
///
/// # 返回值
/// - `String`：跨平台安全的文件名片段
fn sanitize_path_segment(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.trim().chars() {
        if ch.is_control() || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
            out.push('_');
        } else {
            out.push(ch);
        }
    }
    let trimmed = out.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if trimmed.is_empty() {
        "untitled".to_string()
    } else {
        trimmed.chars().take(120).collect()
    }
}

/// 若目标文件已存在，自动追加递增数字后缀避免覆盖已有本地珍藏文件。
///
/// # 参数
/// - `dir`：目标目录
/// - `stem`：基础文件名（不含扩展名）
/// - `ext`：扩展名
///
/// # 返回值
/// - `PathBuf`：不与既有文件冲突的目标路径
fn choose_non_colliding_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let initial = dir.join(format!("{stem}.{ext}"));
    if !initial.exists() {
        return initial;
    }
    for idx in 1..=9999 {
        let candidate = dir.join(format!("{stem} ({idx}).{ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!("{stem}-{}.{ext}", uuid::Uuid::new_v4().simple()))
}

/// 将空白字符串折叠为 `None`。
///
/// # 参数
/// - `value`：输入字符串切片
///
/// # 返回值
/// - `Option<String>`：非空时返回 `Some`
fn non_empty(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}
