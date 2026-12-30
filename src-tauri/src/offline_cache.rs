//! 桌面端三件套明文离线缓存池与离线播放事件补报队列。
//!
//! 目录结构（每个远端 Profile 严格隔离，位于 `<cache_dir>/melo/profiles/<profile_id>/`）：
//! - `index.json`：离线曲目元数据、Auto LRU / Pinned 台账与待补报 `play_events` 队列；
//! - `audio/<audio_hash>_<quality>.<ext>`：100% 标准明文音频文件（外部播放器可直接播放）；
//! - `artwork/<artwork_sha256>.<ext>`：按内容哈希去重的封面文件；
//! - `lyrics/<audio_hash>.<ext>`：原样保真的歌词文件（`.lrc` / `.ttml` / `.yrc` / `.qrc` / `.txt`）。

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use specta::Type;

use crate::config::{
    OfflineCacheFormat, OfflineCacheQuality, RemoteServerProfile, sanitize_profile_id,
};

#[cfg(test)]
mod tests;

/// 离线缓存池中记录的一首已缓存曲目条目。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Type)]
pub struct OfflineTrackEntry {
    /// 稳定缓存键：`<audio_hash>_<quality>_<format>`（远端搬迁目录或重命名仍 100% 命中）。
    pub cache_key: String,
    /// 远端曲目 ID（重连后用于详情关联）。
    #[specta(type = specta_typescript::Number)]
    pub song_id: i64,
    /// 稳定音频内容哈希。
    pub audio_hash: String,
    /// 曲目标题。
    pub title: String,
    /// 艺人名。
    pub artist: String,
    /// 专辑名。
    pub album: Option<String>,
    /// 曲目时长（秒）。
    pub duration_seconds: Option<f64>,
    /// 缓存音质档位。
    pub quality: OfflineCacheQuality,
    /// 缓存封装格式。
    pub format: OfflineCacheFormat,
    /// 音频文件相对 `profiles/<id>/` 的路径（如 `audio/<key>.m4a`）。
    pub audio_rel_path: String,
    /// 音频文件大小（字节）。
    #[specta(type = specta_typescript::Number)]
    pub audio_bytes: u64,
    /// 可选去重封面相对路径（如 `artwork/<sha256>.jpg`）。
    pub artwork_rel_path: Option<String>,
    /// 可选歌词相对路径（如 `lyrics/<audio_hash>.lrc`）。
    pub lyrics_rel_path: Option<String>,
    /// 是否属于「显式固定离线区」（受保护，绝不被 Auto LRU 淘汰）。
    pub pinned: bool,
    /// 最近访问时间戳（毫秒，供 Auto LRU 淘汰排序）。
    #[specta(type = specta_typescript::Number)]
    pub last_accessed_ms: u64,
    /// 缓存落盘时间戳（毫秒）。
    #[specta(type = specta_typescript::Number)]
    pub cached_at_ms: u64,
}

/// 离线期间本地追加记账、待重连幂等补报的单条播放事件。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Type)]
pub struct OfflinePlayEvent {
    /// 客户端生成的唯一幂等键（UUID），服务端按 `play_events.client_event_id` 去重。
    pub client_event_id: String,
    /// 远端曲目 ID（可选）。
    #[specta(type = Option<specta_typescript::Number>)]
    pub song_id: Option<i64>,
    /// 音频内容哈希（远端搬迁重扫后兜底匹配）。
    pub audio_hash: Option<String>,
    /// 播放来源类型。
    pub context_kind: Option<String>,
    /// 播放来源键。
    pub context_key: Option<String>,
    /// 播放来源展示文案。
    pub context_label: Option<String>,
    /// 设备 ID。
    pub device_id: Option<String>,
    /// 默认设备名。
    pub device_default_name: Option<String>,
    /// 平台名。
    pub platform: Option<String>,
    /// 缓存音质档位。
    pub stream_quality: Option<String>,
    /// 开始播放时间（UTC RFC3339）。
    pub started_at: Option<String>,
    /// 结束播放时间（UTC RFC3339）。
    pub ended_at: Option<String>,
    /// 本次实际收听秒数。
    pub listened_seconds: f64,
    /// 曲目总时长秒数。
    pub track_duration_seconds: Option<f64>,
    /// 是否自然播完。
    pub naturally_ended: bool,
}

/// 前端触发单曲缓存/离线固定时传入的曲目元数据。
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct CacheTrackRequest {
    /// 远端 Profile ID。
    pub profile_id: String,
    /// 远端歌曲 ID。
    #[specta(type = specta_typescript::Number)]
    pub song_id: i64,
    /// 稳定 `audio_hash`（若旧版服务端未返回，将回退为 `song-{song_id}`）。
    pub audio_hash: Option<String>,
    /// 曲目标题。
    pub title: String,
    /// 艺人名。
    pub artist: String,
    /// 专辑名。
    pub album: Option<String>,
    /// 曲目时长（秒）。
    pub duration_seconds: Option<f64>,
    /// 原始容器扩展名（`Original` 模式用于确定后缀，如 `flac` / `mp3`）。
    pub source_format: Option<String>,
    /// 是否显式加入固定离线区（true 则不受 Auto LRU 淘汰）。
    pub pinned: bool,
}

/// 单个远端 Profile 离线缓存池统计摘要。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Type)]
pub struct OfflineCacheSummary {
    /// Profile ID。
    pub profile_id: String,
    /// 缓存池绝对路径。
    pub cache_dir: String,
    /// 已缓存曲目总数。
    pub total_tracks: u32,
    /// 固定离线曲目数。
    pub pinned_tracks: u32,
    /// 自动边听边缓存曲目数。
    pub auto_tracks: u32,
    /// 自动缓存池已用字节数。
    #[specta(type = specta_typescript::Number)]
    pub auto_bytes: u64,
    /// 固定离线池已用字节数。
    #[specta(type = specta_typescript::Number)]
    pub pinned_bytes: u64,
    /// 去重封面总字节数。
    #[specta(type = specta_typescript::Number)]
    pub artwork_bytes: u64,
    /// 独立歌词总字节数。
    #[specta(type = specta_typescript::Number)]
    pub lyrics_bytes: u64,
    /// 当前配置的 Auto LRU 上限字节数。
    #[specta(type = specta_typescript::Number)]
    pub max_auto_cache_bytes: u64,
    /// 待补报离线播放事件条数。
    pub pending_play_events: u32,
}

/// 离线播放事件批量补报执行结果。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Type)]
pub struct OfflineFlushResult {
    /// 服务端本次新落库条数。
    pub accepted: u32,
    /// 幂等去重跳过条数。
    pub duplicates: u32,
    /// 服务端忽略的无效条数。
    pub skipped: u32,
    /// 本地队列剩余待补报条数。
    pub remaining: u32,
}

/// 单个 Profile 的持久化索引文件结构（`index.json`）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct OfflineProfileIndex {
    pub tracks: Vec<OfflineTrackEntry>,
    pub pending_play_events: Vec<OfflinePlayEvent>,
}

/// 托管在 Tauri State 中的离线缓存管理器（串行化同目录索引读写，避免并发覆盖）。
pub struct OfflineCacheManager {
    root_dir: PathBuf,
    index_lock: Mutex<()>,
}

impl Default for OfflineCacheManager {
    fn default() -> Self {
        Self::new_default()
    }
}

impl OfflineCacheManager {
    /// 使用系统标准缓存目录构造离线缓存管理器（`<cache_dir>/melo/profiles`）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Self`：管理器实例
    pub fn new_default() -> Self {
        let root = dirs::cache_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("melo")
            .join("profiles");
        Self {
            root_dir: root,
            index_lock: Mutex::new(()),
        }
    }

    /// 使用自定义根目录构造管理器（供单元测试完全隔离磁盘环境）。
    ///
    /// # 参数
    /// - `root_dir`：缓存根目录
    ///
    /// # 返回值
    /// - `Self`：管理器实例
    pub fn new_at(root_dir: PathBuf) -> Self {
        Self {
            root_dir,
            index_lock: Mutex::new(()),
        }
    }

    /// 返回指定 Profile 的独立缓存目录。
    ///
    /// # 参数
    /// - `profile_id`：远端 Profile ID
    ///
    /// # 返回值
    /// - `PathBuf`：`<root>/profiles/<profile_id>` 路径
    pub fn profile_dir(&self, profile_id: &str) -> PathBuf {
        self.root_dir.join(sanitize_profile_id(profile_id))
    }

    /// 列出指定 Profile 当前所有已缓存离线曲目（按最近访问倒序）。
    ///
    /// # 参数
    /// - `profile_id`：远端 Profile ID
    ///
    /// # 返回值
    /// - `Vec<OfflineTrackEntry>`：离线曲目清单
    pub fn list_tracks(&self, profile_id: &str) -> Vec<OfflineTrackEntry> {
        let _guard = self.index_lock.lock().ok();
        let mut index = self.load_index(profile_id);
        index
            .tracks
            .sort_by_key(|a| std::cmp::Reverse(a.last_accessed_ms));
        index.tracks
    }

    /// 返回指定 Profile 的缓存体积与队列统计摘要。
    ///
    /// # 参数
    /// - `profile_id`：远端 Profile ID
    /// - `max_auto_cache_bytes`：当前 Profile 的 Auto LRU 字节上限
    ///
    /// # 返回值
    /// - `OfflineCacheSummary`：统计摘要
    pub fn summary(&self, profile_id: &str, max_auto_cache_bytes: u64) -> OfflineCacheSummary {
        let _guard = self.index_lock.lock().ok();
        let dir = self.profile_dir(profile_id);
        let index = self.load_index(profile_id);
        let mut pinned_tracks = 0u32;
        let mut auto_tracks = 0u32;
        let mut pinned_bytes = 0u64;
        let mut auto_bytes = 0u64;

        for track in &index.tracks {
            if track.pinned {
                pinned_tracks += 1;
                pinned_bytes = pinned_bytes.saturating_add(track.audio_bytes);
            } else {
                auto_tracks += 1;
                auto_bytes = auto_bytes.saturating_add(track.audio_bytes);
            }
        }

        OfflineCacheSummary {
            profile_id: sanitize_profile_id(profile_id),
            cache_dir: dir.to_string_lossy().into_owned(),
            total_tracks: pinned_tracks + auto_tracks,
            pinned_tracks,
            auto_tracks,
            auto_bytes,
            pinned_bytes,
            artwork_bytes: dir_total_bytes(&dir.join("artwork")),
            lyrics_bytes: dir_total_bytes(&dir.join("lyrics")),
            max_auto_cache_bytes,
            pending_play_events: u32::try_from(index.pending_play_events.len()).unwrap_or(u32::MAX),
        }
    }

    /// 将单首曲目按「三件套分离缓存」写入本地缓存池（供远端拉流下载与单元测试共用）。
    ///
    /// # 参数
    /// - `profile_id`：远端 Profile ID
    /// - `max_auto_cache_bytes`：Auto LRU 上限
    /// - `req`：曲目元信息与固定标记
    /// - `quality`：音质档位
    /// - `format`：封装格式
    /// - `audio_ext`：音频文件扩展名（不含点号）
    /// - `audio_data`：明文音频字节
    /// - `artwork`：可选 `(扩展名, 图片字节)`
    /// - `lyrics`：可选 `(扩展名, 歌词原文)`
    ///
    /// # 返回值
    /// - `Result<OfflineTrackEntry, String>`：落盘后的缓存条目
    #[allow(clippy::too_many_arguments)]
    pub fn store_cached_track(
        &self,
        profile_id: &str,
        max_auto_cache_bytes: u64,
        req: &CacheTrackRequest,
        quality: OfflineCacheQuality,
        format: OfflineCacheFormat,
        audio_ext: &str,
        audio_data: &[u8],
        artwork: Option<(&str, &[u8])>,
        lyrics: Option<(&str, &str)>,
    ) -> Result<OfflineTrackEntry, String> {
        let _guard = self
            .index_lock
            .lock()
            .map_err(|_| "offline cache lock poisoned".to_string())?;
        let dir = self.profile_dir(profile_id);
        let audio_dir = dir.join("audio");
        let artwork_dir = dir.join("artwork");
        let lyrics_dir = dir.join("lyrics");
        fs::create_dir_all(&audio_dir)
            .map_err(|e| format!("create audio cache dir failed: {e}"))?;
        fs::create_dir_all(&artwork_dir)
            .map_err(|e| format!("create artwork cache dir failed: {e}"))?;
        fs::create_dir_all(&lyrics_dir)
            .map_err(|e| format!("create lyrics cache dir failed: {e}"))?;

        let audio_hash = req
            .audio_hash
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(sanitize_file_token)
            .unwrap_or_else(|| format!("song-{}", req.song_id));
        let cache_key = build_cache_key(&audio_hash, quality, format);
        let clean_ext = sanitize_ext(audio_ext, "mp3");
        let audio_rel_path = format!("audio/{cache_key}.{clean_ext}");
        write_atomic(&dir.join(&audio_rel_path), audio_data)?;

        // 封面按内容 SHA-256 去重：同一专辑多曲仅存 1 份
        let artwork_rel_path = if let Some((art_ext, art_bytes)) = artwork
            && !art_bytes.is_empty()
        {
            let art_hash = sha256_hex(art_bytes);
            let ext = sanitize_ext(art_ext, "jpg");
            let rel = format!("artwork/{art_hash}.{ext}");
            let full = dir.join(&rel);
            if !full.exists() {
                write_atomic(&full, art_bytes)?;
            }
            Some(rel)
        } else {
            None
        };

        // 歌词按 audio_hash 独立保存（原样保留 .lrc/.ttml/.yrc/.qrc 等扩展名）
        let lyrics_rel_path = if let Some((lyr_ext, lyr_text)) = lyrics
            && !lyr_text.trim().is_empty()
        {
            let ext = sanitize_ext(lyr_ext, "lrc");
            let rel = format!("lyrics/{audio_hash}.{ext}");
            write_atomic(&dir.join(&rel), lyr_text.as_bytes())?;
            Some(rel)
        } else {
            None
        };

        let now = unix_now_ms();
        let mut index = self.load_index(profile_id);
        let previously_pinned = index
            .tracks
            .iter()
            .find(|t| t.cache_key == cache_key)
            .is_some_and(|t| t.pinned);

        let entry = OfflineTrackEntry {
            cache_key: cache_key.clone(),
            song_id: req.song_id,
            audio_hash,
            title: req.title.clone(),
            artist: req.artist.clone(),
            album: req.album.clone(),
            duration_seconds: req.duration_seconds,
            quality,
            format,
            audio_rel_path,
            audio_bytes: u64::try_from(audio_data.len()).unwrap_or(0),
            artwork_rel_path,
            lyrics_rel_path,
            pinned: req.pinned || previously_pinned,
            last_accessed_ms: now,
            cached_at_ms: now,
        };

        index.tracks.retain(|t| t.cache_key != cache_key);
        index.tracks.push(entry.clone());

        evict_auto_lru(&dir, &mut index, max_auto_cache_bytes);
        prune_unreferenced_assets(&dir, &index);
        self.save_index(profile_id, &index)?;
        Ok(entry)
    }

    /// 从远端 Melo 服务端拉取音频流、封面与歌词并落入本地三件套离线缓存池。
    ///
    /// # 参数
    /// - `profile`：目标远端服务端 Profile
    /// - `req`：曲目信息与是否固定离线标记
    ///
    /// # 返回值
    /// - `Result<OfflineTrackEntry, String>`：落盘后的缓存条目
    pub async fn cache_track_from_remote(
        &self,
        profile: &RemoteServerProfile,
        req: &CacheTrackRequest,
    ) -> Result<OfflineTrackEntry, String> {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(120))
            .build()
            .map_err(|err| format!("build http client failed: {err}"))?;

        let quality_param = quality_as_str(profile.cache_quality);
        let format_param = match profile.cache_format {
            OfflineCacheFormat::Original => "",
            OfflineCacheFormat::M4a => "&format=m4a",
        };
        let stream_url = format!(
            "{}/api/library/songs/{}/stream?quality={quality_param}{format_param}",
            profile.base_url.trim_end_matches('/'),
            req.song_id
        );

        let mut stream_req = client.get(&stream_url);
        if !profile.token.is_empty() {
            stream_req = stream_req.bearer_auth(&profile.token);
        }
        let stream_resp = stream_req
            .send()
            .await
            .map_err(|err| format!("download remote audio failed: {err}"))?;
        if !stream_resp.status().is_success() {
            return Err(format!(
                "download remote audio returned HTTP {}",
                stream_resp.status().as_u16()
            ));
        }
        let audio_ext = detect_audio_ext(
            stream_resp
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            profile.cache_format,
            req.source_format.as_deref(),
        );
        let audio_bytes = stream_resp
            .bytes()
            .await
            .map_err(|err| format!("read remote audio body failed: {err}"))?;

        // 尽力拉取封面（无封面时静默跳过）
        let artwork_url = format!(
            "{}/api/library/songs/{}/artwork",
            profile.base_url.trim_end_matches('/'),
            req.song_id
        );
        let mut art_req = client.get(&artwork_url);
        if !profile.token.is_empty() {
            art_req = art_req.bearer_auth(&profile.token);
        }
        let artwork_owned = match art_req.send().await {
            Ok(resp) if resp.status().is_success() => {
                let ext = detect_image_ext(
                    resp.headers()
                        .get(reqwest::header::CONTENT_TYPE)
                        .and_then(|v| v.to_str().ok()),
                );
                resp.bytes().await.ok().map(|b| (ext, b.to_vec()))
            }
            _ => None,
        };

        // 尽力拉取歌词原文（支持 .ttml/.yrc/.qrc/.lrc 原样保真）
        let lyrics_url = format!(
            "{}/api/library/songs/{}/lyrics",
            profile.base_url.trim_end_matches('/'),
            req.song_id
        );
        let mut lyr_req = client.get(&lyrics_url);
        if !profile.token.is_empty() {
            lyr_req = lyr_req.bearer_auth(&profile.token);
        }
        let lyrics_owned = match lyr_req.send().await {
            Ok(resp) if resp.status().is_success() => {
                resp.json::<serde_json::Value>().await.ok().and_then(|val| {
                    let data = val.get("data")?;
                    let raw = data.get("raw").and_then(|v| v.as_str())?;
                    if raw.trim().is_empty() {
                        return None;
                    }
                    let fmt = data.get("format").and_then(|v| v.as_str()).unwrap_or("lrc");
                    Some((fmt.to_string(), raw.to_string()))
                })
            }
            _ => None,
        };

        self.store_cached_track(
            &profile.id,
            profile.max_auto_cache_bytes,
            req,
            profile.cache_quality,
            profile.cache_format,
            &audio_ext,
            &audio_bytes,
            artwork_owned
                .as_ref()
                .map(|(ext, bytes)| (ext.as_str(), bytes.as_slice())),
            lyrics_owned
                .as_ref()
                .map(|(ext, text)| (ext.as_str(), text.as_str())),
        )
    }

    /// 切换已缓存曲目的「显式固定离线（Pinned）」保护状态。
    ///
    /// # 参数
    /// - `profile_id`：远端 Profile ID
    /// - `cache_key`：目标缓存键
    /// - `pinned`：是否固定保护
    /// - `max_auto_cache_bytes`：取消固定后按需触发 Auto LRU 检查的上限
    ///
    /// # 返回值
    /// - `Result<OfflineTrackEntry, String>`：更新后的条目
    pub fn set_track_pinned(
        &self,
        profile_id: &str,
        cache_key: &str,
        pinned: bool,
        max_auto_cache_bytes: u64,
    ) -> Result<OfflineTrackEntry, String> {
        let _guard = self
            .index_lock
            .lock()
            .map_err(|_| "offline cache lock poisoned".to_string())?;
        let dir = self.profile_dir(profile_id);
        let mut index = self.load_index(profile_id);
        let updated = {
            let Some(track) = index.tracks.iter_mut().find(|t| t.cache_key == cache_key) else {
                return Err(format!("offline track not found: {cache_key}"));
            };
            track.pinned = pinned;
            track.last_accessed_ms = unix_now_ms();
            track.clone()
        };
        if !pinned {
            evict_auto_lru(&dir, &mut index, max_auto_cache_bytes);
            prune_unreferenced_assets(&dir, &index);
        }
        self.save_index(profile_id, &index)?;
        Ok(updated)
    }

    /// 清空指定 Profile 的「自动边听边缓存区（Auto LRU）」，严格保留所有「固定离线区（Pinned）」曲目。
    ///
    /// # 参数
    /// - `profile_id`：远端 Profile ID
    ///
    /// # 返回值
    /// - `Result<u32, String>`：清理掉的自动缓存曲目数量
    pub fn clear_auto_cache(&self, profile_id: &str) -> Result<u32, String> {
        let _guard = self
            .index_lock
            .lock()
            .map_err(|_| "offline cache lock poisoned".to_string())?;
        let dir = self.profile_dir(profile_id);
        let mut index = self.load_index(profile_id);
        let mut removed = 0u32;
        index.tracks.retain(|track| {
            if track.pinned {
                true
            } else {
                let _ = fs::remove_file(dir.join(&track.audio_rel_path));
                removed += 1;
                false
            }
        });
        prune_unreferenced_assets(&dir, &index);
        self.save_index(profile_id, &index)?;
        Ok(removed)
    }

    /// 将缓存中的明文音频按可读文件名（`艺人 - 歌名.<ext>`）导出到用户指定目录，并附带同干名歌词文件（若有）。
    ///
    /// 绝不修改或移动内部缓存池原文件。
    ///
    /// # 参数
    /// - `profile_id`：远端 Profile ID
    /// - `cache_key`：缓存键
    /// - `target_dir`：目标导出目录
    ///
    /// # 返回值
    /// - `Result<String, String>`：导出后的音频文件绝对路径
    pub fn export_readable_copy(
        &self,
        profile_id: &str,
        cache_key: &str,
        target_dir: &Path,
    ) -> Result<String, String> {
        let _guard = self
            .index_lock
            .lock()
            .map_err(|_| "offline cache lock poisoned".to_string())?;
        let dir = self.profile_dir(profile_id);
        let index = self.load_index(profile_id);
        let Some(track) = index.tracks.iter().find(|t| t.cache_key == cache_key) else {
            return Err(format!("offline track not found: {cache_key}"));
        };

        let src_audio = dir.join(&track.audio_rel_path);
        if !src_audio.is_file() {
            return Err("cached audio file missing on disk".to_string());
        }
        fs::create_dir_all(target_dir).map_err(|e| format!("create export dir failed: {e}"))?;

        let ext = src_audio
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("mp3");
        let stem = sanitize_export_stem(&format!("{} - {}", track.artist, track.title));
        let dest_audio = target_dir.join(format!("{stem}.{ext}"));
        fs::copy(&src_audio, &dest_audio).map_err(|e| format!("export audio copy failed: {e}"))?;

        if let Some(ref lyr_rel) = track.lyrics_rel_path {
            let src_lyr = dir.join(lyr_rel);
            if src_lyr.is_file() {
                let lyr_ext = src_lyr
                    .extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or("lrc");
                let _ = fs::copy(&src_lyr, target_dir.join(format!("{stem}.{lyr_ext}")));
            }
        }

        Ok(dest_audio.to_string_lossy().into_owned())
    }

    /// 在操作系统文件管理器中打开缓存音频所在目录。
    ///
    /// # 参数
    /// - `profile_id`：远端 Profile ID
    /// - `cache_key`：缓存键
    ///
    /// # 返回值
    /// - `Result<(), String>`：打开成功返回 `Ok(())`
    pub fn reveal_track_in_file_manager(
        &self,
        profile_id: &str,
        cache_key: &str,
    ) -> Result<(), String> {
        let dir = self.profile_dir(profile_id);
        let target_dir = {
            let _guard = self
                .index_lock
                .lock()
                .map_err(|_| "offline cache lock poisoned".to_string())?;
            let index = self.load_index(profile_id);
            let Some(track) = index.tracks.iter().find(|t| t.cache_key == cache_key) else {
                return Err(format!("offline track not found: {cache_key}"));
            };
            dir.join(&track.audio_rel_path)
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or(dir)
        };
        open::that(&target_dir).map_err(|e| format!("open file manager failed: {e}"))
    }

    /// 追加一条离线播放事件到本地队列（自动补齐唯一 UUID `client_event_id`）。
    ///
    /// # 参数
    /// - `profile_id`：远端 Profile ID
    /// - `event`：待记账的离线播放事件
    ///
    /// # 返回值
    /// - `Result<u32, String>`：入队后当前待补报总条数
    pub fn enqueue_play_event(
        &self,
        profile_id: &str,
        mut event: OfflinePlayEvent,
    ) -> Result<u32, String> {
        let _guard = self
            .index_lock
            .lock()
            .map_err(|_| "offline cache lock poisoned".to_string())?;
        if event.client_event_id.trim().is_empty() {
            event.client_event_id = uuid::Uuid::new_v4().to_string();
        }
        let mut index = self.load_index(profile_id);
        if !index
            .pending_play_events
            .iter()
            .any(|e| e.client_event_id == event.client_event_id)
        {
            index.pending_play_events.push(event);
            self.save_index(profile_id, &index)?;
        }
        Ok(u32::try_from(index.pending_play_events.len()).unwrap_or(u32::MAX))
    }

    /// 将本地队列中的离线播放事件批量幂等补报至远端 `/api/stats/play-events/batch`。
    ///
    /// # 参数
    /// - `profile`：目标远端 Profile
    ///
    /// # 返回值
    /// - `Result<OfflineFlushResult, String>`：本次补报结果与剩余条数
    pub async fn flush_play_events(
        &self,
        profile: &RemoteServerProfile,
    ) -> Result<OfflineFlushResult, String> {
        let pending = {
            let _guard = self
                .index_lock
                .lock()
                .map_err(|_| "offline cache lock poisoned".to_string())?;
            self.load_index(&profile.id).pending_play_events
        };
        if pending.is_empty() {
            return Ok(OfflineFlushResult {
                accepted: 0,
                duplicates: 0,
                skipped: 0,
                remaining: 0,
            });
        }

        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(20))
            .build()
            .map_err(|e| format!("build http client failed: {e}"))?;
        let url = format!(
            "{}/api/stats/play-events/batch",
            profile.base_url.trim_end_matches('/')
        );
        let mut req = client
            .post(&url)
            .json(&serde_json::json!({ "events": pending }));
        if !profile.token.is_empty() {
            req = req.bearer_auth(&profile.token);
        }

        let resp = req
            .send()
            .await
            .map_err(|e| format!("flush offline play events failed: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!(
                "flush offline play events returned HTTP {}",
                resp.status().as_u16()
            ));
        }

        let body: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| format!("decode batch response failed: {e}"))?;
        let data = body
            .get("data")
            .ok_or_else(|| "missing data in batch response".to_string())?;
        let accepted = data.get("accepted").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        let duplicates = data.get("duplicates").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        let skipped = data.get("skipped").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        let acked: HashSet<String> = data
            .get("acknowledged_client_event_ids")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();

        let remaining = {
            let _guard = self
                .index_lock
                .lock()
                .map_err(|_| "offline cache lock poisoned".to_string())?;
            let mut index = self.load_index(&profile.id);
            index
                .pending_play_events
                .retain(|evt| !acked.contains(&evt.client_event_id));
            self.save_index(&profile.id, &index)?;
            u32::try_from(index.pending_play_events.len()).unwrap_or(u32::MAX)
        };

        Ok(OfflineFlushResult {
            accepted,
            duplicates,
            skipped,
            remaining,
        })
    }

    fn load_index(&self, profile_id: &str) -> OfflineProfileIndex {
        let path = self.profile_dir(profile_id).join("index.json");
        let Ok(raw) = fs::read_to_string(&path) else {
            return OfflineProfileIndex::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    fn save_index(&self, profile_id: &str, index: &OfflineProfileIndex) -> Result<(), String> {
        let dir = self.profile_dir(profile_id);
        fs::create_dir_all(&dir).map_err(|e| format!("create profile cache dir failed: {e}"))?;
        let payload = serde_json::to_string_pretty(index)
            .map_err(|e| format!("serialize offline index failed: {e}"))?;
        write_atomic(&dir.join("index.json"), payload.as_bytes())
    }
}

/// 构造稳定离线缓存键：`<audio_hash>_<quality>_<format>`。
///
/// # 参数
/// - `audio_hash`：音频流内容哈希
/// - `quality`：音质档位
/// - `format`：目标封装格式
///
/// # 返回值
/// - `String`：稳定缓存键
pub fn build_cache_key(
    audio_hash: &str,
    quality: OfflineCacheQuality,
    format: OfflineCacheFormat,
) -> String {
    let q = quality_as_str(quality);
    let f = match format {
        OfflineCacheFormat::Original => "orig",
        OfflineCacheFormat::M4a => "m4a",
    };
    format!("{}_{q}_{f}", sanitize_file_token(audio_hash))
}

/// 按最久未访问顺序淘汰非固定（`pinned == false`）的自动缓存音频，严格保护固定离线区。
fn evict_auto_lru(dir: &Path, index: &mut OfflineProfileIndex, max_auto_bytes: u64) {
    let mut auto_total: u64 = index
        .tracks
        .iter()
        .filter(|t| !t.pinned)
        .map(|t| t.audio_bytes)
        .sum();
    if auto_total <= max_auto_bytes {
        return;
    }

    // 收集所有非固定项，按 last_accessed_ms 升序淘汰最旧的
    let mut candidates: Vec<(String, u64, u64, String)> = index
        .tracks
        .iter()
        .filter(|t| !t.pinned)
        .map(|t| {
            (
                t.cache_key.clone(),
                t.last_accessed_ms,
                t.audio_bytes,
                t.audio_rel_path.clone(),
            )
        })
        .collect();
    candidates.sort_by_key(|(_, ts, _, _)| *ts);

    let mut evicted_keys = HashSet::new();
    for (key, _, bytes, rel_path) in candidates {
        if auto_total <= max_auto_bytes {
            break;
        }
        let _ = fs::remove_file(dir.join(&rel_path));
        auto_total = auto_total.saturating_sub(bytes);
        evicted_keys.insert(key);
    }

    if !evicted_keys.is_empty() {
        index
            .tracks
            .retain(|t| !evicted_keys.contains(&t.cache_key));
    }
}

/// 清理已不再被任何缓存曲目引用的孤立封面与歌词文件。
fn prune_unreferenced_assets(dir: &Path, index: &OfflineProfileIndex) {
    let referenced_art: HashSet<&str> = index
        .tracks
        .iter()
        .filter_map(|t| t.artwork_rel_path.as_deref())
        .collect();
    let referenced_lyr: HashSet<&str> = index
        .tracks
        .iter()
        .filter_map(|t| t.lyrics_rel_path.as_deref())
        .collect();

    prune_subdir(dir, "artwork", &referenced_art);
    prune_subdir(dir, "lyrics", &referenced_lyr);
}

fn prune_subdir(dir: &Path, sub: &str, referenced: &HashSet<&str>) {
    let Ok(entries) = fs::read_dir(dir.join(sub)) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let rel = format!("{sub}/{name}");
        if !referenced.contains(rel.as_str()) {
            let _ = fs::remove_file(&path);
        }
    }
}

fn write_atomic(target: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::sync::atomic::{AtomicU64, Ordering};

    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create parent dir failed: {e}"))?;
    }
    let file_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("cache");
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_name = format!(".{file_name}.tmp-{}-{seq}", std::process::id());
    let tmp = target
        .parent()
        .map(|p| p.join(&tmp_name))
        .unwrap_or_else(|| PathBuf::from(&tmp_name));

    if let Err(err) = fs::write(&tmp, bytes) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("write tmp file failed: {err}"));
    }
    if let Err(err) = fs::rename(&tmp, target) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("rename tmp file failed: {err}"));
    }
    Ok(())
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn quality_as_str(q: OfflineCacheQuality) -> &'static str {
    match q {
        OfflineCacheQuality::Original => "original",
        OfflineCacheQuality::High => "high",
        OfflineCacheQuality::Balanced => "balanced",
        OfflineCacheQuality::Saver => "saver",
    }
}

fn detect_audio_ext(
    content_type: Option<&str>,
    format: OfflineCacheFormat,
    source_format: Option<&str>,
) -> String {
    if format == OfflineCacheFormat::M4a {
        return "m4a".to_string();
    }
    if let Some(ct) = content_type {
        let lower = ct.to_ascii_lowercase();
        if lower.contains("flac") {
            return "flac".to_string();
        }
        if lower.contains("mp4") || lower.contains("m4a") || lower.contains("aac") {
            return "m4a".to_string();
        }
        if lower.contains("ogg") || lower.contains("opus") {
            return "ogg".to_string();
        }
        if lower.contains("wav") {
            return "wav".to_string();
        }
        if lower.contains("mpeg") || lower.contains("mp3") {
            return "mp3".to_string();
        }
    }
    sanitize_ext(source_format.unwrap_or("mp3"), "mp3")
}

fn detect_image_ext(content_type: Option<&str>) -> String {
    match content_type.unwrap_or("").to_ascii_lowercase().as_str() {
        ct if ct.contains("png") => "png".to_string(),
        ct if ct.contains("webp") => "webp".to_string(),
        _ => "jpg".to_string(),
    }
}

fn sanitize_file_token(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "unknown".to_string()
    } else {
        cleaned
    }
}

fn sanitize_ext(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .trim()
        .trim_start_matches('.')
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if cleaned.is_empty() {
        fallback.to_string()
    } else {
        cleaned
    }
}

fn sanitize_export_stem(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            other => other,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        "track".to_string()
    } else {
        trimmed.to_string()
    }
}

fn dir_total_bytes(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

fn unix_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}
