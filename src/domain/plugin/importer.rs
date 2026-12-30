use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tempfile::TempPath;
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
static DOWNLOADS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);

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
    /// 可选导入子目录，必须位于配置的 import_target_dir（默认 downloads）下。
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
        let _slot = DOWNLOADS.try_acquire().map_err(|_| PluginError::Busy)?;
        let resolved = self.registry.resolve_stream(plugin_id, req).await?;
        let bridge = self.registry.http_bridge_for(plugin_id)?;
        let cache_dir = self.resolve_stream_cache_dir();
        // 缓存不属于原曲写回，但绝不能把受保护目录当作可清理的缓存区。
        let repo =
            crate::domain::library::repository::LibraryRepository::new(self.settings.clone());
        if repo
            .is_path_under_read_only_root(&cache_dir)
            .await
            .map_err(|err| PluginError::Permission(err.to_string()))?
        {
            return Err(PluginError::Permission(
                "stream_cache_read_only_root".into(),
            ));
        }
        let cache_dir = checked_directory(&cache_dir, &cache_dir).await?;
        let _guard = STREAM_CACHE_LOCK.lock().await;

        let ext = sanitize_audio_extension(&resolved.format);
        let cache_key = compute_cache_key(
            plugin_id,
            &req.track_id,
            req.preferred_quality.as_deref().unwrap_or("default"),
            resolved.quality.as_deref().unwrap_or(""),
        );
        let final_path = cache_dir.join(format!("{cache_key}.{ext}"));

        if final_path
            .symlink_metadata()
            .is_ok_and(|meta| meta.is_file() && !expired(&meta, STREAM_CACHE_TTL))
        {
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

        let staging = download_stream(&bridge, &resolved, &cache_dir, ".part").await?;
        trim_stream_cache(&cache_dir, staging.metadata()?.len()).await?;
        staging
            .persist_noclobber(&final_path)
            .map_err(|e| PluginError::Io(e.error.to_string()))?;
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

        let _slot = DOWNLOADS.try_acquire().map_err(|_| PluginError::Busy)?;
        let root = self.resolve_import_target_dir();
        let target_root = import_target(&root, req.target_dir.as_deref())?;
        check_writable(library, &target_root).await?;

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
                    external_id: None,
                    prefer_verbatim: Some(true),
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
        let ext = sanitize_audio_extension(&resolved.format);
        let album_dir = target_root
            .join(sanitize_path_segment(&final_artist))
            .join(sanitize_path_segment(&final_album));
        check_writable(library, &album_dir).await?;
        let album_dir = checked_directory(&root, &album_dir).await?;
        check_writable(library, &album_dir).await?;

        let file_stem = match final_track_no {
            Some(no) if no > 0 => format!("{no:02} - {}", sanitize_path_segment(&final_title)),
            _ => sanitize_path_segment(&final_title),
        };
        let staging =
            download_stream(&source_bridge, &resolved, &album_dir, &format!(".{ext}")).await?;
        check_writable(library, &staging).await?;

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
            ..Default::default()
        };
        // 临时路径的所有权移入阻塞任务；即使 HTTP 请求被取消也会在写入结束后清除。
        let staging = tokio::task::spawn_blocking(move || {
            write_embedded_tags_atomic(&staging, &patch, false).map_err(|err| {
                PluginError::Io(format!("embed_tags_before_import_failed: {err}"))
            })?;
            Ok::<_, PluginError>(staging)
        })
        .await
        .map_err(|err| PluginError::Io(format!("tag_write_task_join_failed: {err}")))??;

        // 8. 提交前复核目录和只读状态，不依赖 exists + rename 的竞态检查。
        check_writable(library, &staging).await?;
        if album_dir.canonicalize()? != album_dir {
            return Err(PluginError::Permission("import directory changed".into()));
        }
        let final_path = commit_import(staging, &album_dir, &file_stem, &ext)?;
        let final_path_str = final_path.to_string_lossy().into_owned();
        let song_id = library
            .ensure_song_id_for_path(&final_path)
            .await
            .map_err(|err| {
                PluginError::Io(format!("library_index_imported_track_failed: {err}"))
            })?;

        let song = library
            .repository()
            .song_by_id(song_id)
            .await
            .map_err(|err| PluginError::Io(format!("query_imported_song_failed: {err}")))?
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

    fn resolve_stream_cache_dir(&self) -> PathBuf {
        // 仅管理 Melo 自有命名空间，不能把配置目录中的其他文件当成缓存清除。
        self.settings
            .config_base_dir()
            .join(&self.settings.plugins.stream_cache_dir)
            .join(".melo-streams-v1")
    }

    fn resolve_import_target_dir(&self) -> PathBuf {
        self.settings.config_base_dir().join(
            self.settings
                .plugins
                .import_target_dir
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("downloads"),
        )
    }
}

async fn check_writable(library: &LibraryService, path: &Path) -> PluginResult<()> {
    library
        .check_writable(path)
        .await
        .map_err(|e| PluginError::Permission(e.to_string()))
}

/// 配置指定可信根；请求只可缩小范围，不可替换可信根。
pub(super) fn import_target(root: &Path, value: Option<&str>) -> PluginResult<PathBuf> {
    let path = root.join(value.map(str::trim).unwrap_or(""));
    if !path.starts_with(root)
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir))
    {
        return Err(PluginError::Permission(
            "import path outside configured target".into(),
        ));
    }
    Ok(path)
}

/// 从受信根逐级建目录；对已存在的目录先检查再下钻，避免递归穿过外部链接。
pub(super) async fn checked_directory(root: &Path, dir: &Path) -> PluginResult<PathBuf> {
    let denied = || PluginError::Permission("unsafe plugin directory".into());
    let relative = dir.strip_prefix(root).map_err(|_| denied())?;
    tokio::fs::create_dir_all(root).await?;
    if !tokio::fs::symlink_metadata(root).await?.is_dir() {
        return Err(denied());
    }
    let root = tokio::fs::canonicalize(root).await?;
    let mut current = root.clone();
    for part in relative.components() {
        let Component::Normal(name) = part else {
            return Err(denied());
        };
        current.push(name);
        if let Err(err) = tokio::fs::create_dir(&current).await
            && err.kind() != std::io::ErrorKind::AlreadyExists
        {
            return Err(err.into());
        }
        if !tokio::fs::symlink_metadata(&current).await?.is_dir()
            || !tokio::fs::canonicalize(&current).await?.starts_with(&root)
        {
            return Err(denied());
        }
    }
    Ok(current)
}

// 全局串行缓存提交与去重，避免同一首歌被并发写入，磁盘峰值最多增加一份下载。
static STREAM_CACHE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
const MAX_STREAM_CACHE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const STREAM_CACHE_TTL: Duration = Duration::from_secs(7 * 24 * 60 * 60);

fn expired(meta: &std::fs::Metadata, ttl: Duration) -> bool {
    meta.modified()
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age >= ttl)
}

pub(super) async fn trim_stream_cache(dir: &Path, incoming: u64) -> PluginResult<()> {
    let mut entries = tokio::fs::read_dir(dir).await?;
    let mut files = Vec::new();
    let mut total = incoming;
    while let Some(entry) = entries.next_entry().await? {
        let path = entry.path();
        let Some(stem) = path.file_stem().and_then(|v| v.to_str()) else {
            continue;
        };
        let Some(ext) = path.extension().and_then(|v| v.to_str()) else {
            continue;
        };
        if !entry.file_type().await?.is_file() {
            continue;
        }
        let meta = entry.metadata().await?;
        if ext == "part"
            && stem.starts_with(".melo-import-")
            && expired(&meta, Duration::from_secs(86400))
        {
            tokio::fs::remove_file(&path).await?;
            continue;
        }
        if stem.len() != 32
            || !stem.bytes().all(|b| b.is_ascii_hexdigit())
            || sanitize_audio_extension(ext) != ext
        {
            continue;
        }
        if expired(&meta, STREAM_CACHE_TTL) {
            tokio::fs::remove_file(&path).await?;
            continue;
        }
        total = total.saturating_add(meta.len());
        files.push((meta.modified()?, path, meta.len()));
    }
    if total > MAX_STREAM_CACHE_BYTES {
        files.sort_unstable();
        for (_, path, len) in files {
            tokio::fs::remove_file(path).await?;
            total -= len;
            if total <= MAX_STREAM_CACHE_BYTES {
                break;
            }
        }
    }
    Ok(())
}

/// 未成功提交时由 TempPath 回收文件，覆盖下载取消、flush 及提交失败等路径。
async fn download_stream(
    bridge: &PluginHttpBridge,
    resolved: &StreamResolveResponse,
    parent: &Path,
    suffix: &str,
) -> PluginResult<TempPath> {
    let resp = bridge
        .open_allowed_stream(&resolved.url, &resolved.headers)
        .await?;
    if resp
        .content_length()
        .is_some_and(|len| len > MAX_AUDIO_DOWNLOAD_BYTES)
    {
        return Err(PluginError::Http("audio stream exceeds size limit".into()));
    }
    let (handle, temp) = tempfile::Builder::new()
        .prefix(".melo-import-")
        .suffix(suffix)
        .tempfile_in(parent)?
        .into_parts();
    let mut file = tokio::fs::File::from_std(handle);
    let mut stream = resp.bytes_stream();
    let mut total = 0u64;
    while let Some(chunk) = stream.next().await {
        let chunk =
            chunk.map_err(|err| PluginError::Http(format!("download stream failed: {err}")))?;
        total = total.saturating_add(chunk.len() as u64);
        if total > MAX_AUDIO_DOWNLOAD_BYTES {
            return Err(PluginError::Http("audio stream exceeds size limit".into()));
        }
        file.write_all(&chunk).await?;
    }
    file.flush().await?;
    drop(file);
    if total == 0 {
        return Err(PluginError::Http("downloaded audio stream is empty".into()));
    }
    Ok(temp)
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

/// 计算在线流缓存键（SHA-256 前 16 字节十六进制）。
///
/// # 参数
/// - `plugin_id`：插件 ID
/// - `track_id`：曲目 ID
/// - `quality`：音质标识
/// - `resolved_quality`：实际音质；不将短效签名 URL 作为歌曲身份
///
/// # 返回值
/// - `String`：稳定缓存键
fn compute_cache_key(
    plugin_id: &str,
    track_id: &str,
    quality: &str,
    resolved_quality: &str,
) -> String {
    let mut hasher = Sha256::new();
    for value in [plugin_id, track_id, quality, resolved_quality] {
        hasher.update((value.len() as u64).to_be_bytes());
        hasher.update(value.as_bytes());
    }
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

/// 目标已存在时以序号重试，绝不覆盖原文件。
pub(super) fn commit_import(
    mut temp: TempPath,
    dir: &Path,
    stem: &str,
    ext: &str,
) -> PluginResult<PathBuf> {
    for idx in 0..=9999 {
        let next = if idx == 0 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem} ({idx}).{ext}")
        };
        let path = dir.join(next);
        match temp.persist_noclobber(&path) {
            Ok(()) => return Ok(path),
            Err(err) if err.error.kind() == std::io::ErrorKind::AlreadyExists => temp = err.path,
            Err(err) => return Err(err.error.into()),
        }
    }
    Err(PluginError::Io("too many import name collisions".into()))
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
