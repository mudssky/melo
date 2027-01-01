//! 桌面端三件套明文离线缓存池与离线播放事件补报队列。
//!
//! 目录结构（每个远端 Profile 严格隔离，位于 `<cache_dir>/melo/profiles/<profile_id>/`）：
//! - `index.json`：离线曲目元数据、Auto LRU / Pinned 台账与待补报 `play_events` 队列；
//! - `audio/<audio_hash>_<quality>.<ext>`：100% 标准明文音频文件（外部播放器可直接播放）；
//! - `artwork/<artwork_sha256>.<ext>`：按内容哈希去重的封面文件；
//! - `lyrics/<audio_hash>.<ext>`：原样保真的歌词文件（`.lrc` / `.ttml` / `.yrc` / `.qrc` / `.txt`）。

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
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

/// 显式迁移远端缓存到本地曲库的筛选范围。
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum OfflineMigrationScope {
    /// 仅迁移已显式固定离线（Pinned）的曲目（默认安全）。
    #[default]
    PinnedOnly,
    /// 迁移全部已缓存曲目（包含 Auto LRU 与 Pinned）。
    AllCached,
}

/// 显式迁移远端缓存到本地曲库的文件落地方式。
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum OfflineMigrationMode {
    /// 复制音频与伴生文件到目标曲库目录，保留缓存池不变（默认安全）。
    #[default]
    Copy,
    /// 同分区硬链接秒级迁移，跨分区 `EXDEV` 时自动回退为安全复制。
    Hardlink,
    /// 移动音频至目标曲库目录，并从离线缓存池台账移除对应条目。
    Move,
}

/// 显式「迁移远端缓存到本地曲库」请求参数。
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct MigrateOfflineCacheRequest {
    /// 可选远端 Profile ID；传 `None` 表示遍历迁移全部远端档案的离线缓存。
    pub profile_id: Option<String>,
    /// 迁移范围（仅固定离线 vs 全部缓存）。
    #[serde(default)]
    pub scope: OfflineMigrationScope,
    /// 文件落地方式（复制 / 硬链接 / 移动）。
    #[serde(default)]
    pub mode: OfflineMigrationMode,
    /// 目标本地音乐曲库目录（绝对路径）。
    pub target_dir: String,
    /// 联网时是否优先尝试为转码副本拉取远端原档无损落地（离线或失败时自动回退迁移本地转码副本）。
    #[serde(default)]
    pub prefer_original_when_online: bool,
}

/// 显式「迁移远端缓存到本地曲库」执行汇总报告。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Type)]
pub struct OfflineMigrationReport {
    /// 成功迁移落盘的曲目数。
    pub migrated_count: u32,
    /// 因目标目录已存在同内容文件而幂等跳过的曲目数。
    pub skipped_count: u32,
    /// 迁移失败的曲目数。
    pub failed_count: u32,
    /// 成功迁移中属于「原档无损」的曲目数。
    pub lossless_count: u32,
    /// 成功迁移中属于「转码副本」的曲目数。
    pub transcoded_count: u32,
    /// 成功迁移的音频总字节数。
    #[specta(type = specta_typescript::Number)]
    pub total_bytes: u64,
    /// 目标本地音乐曲库目录路径。
    pub target_dir: String,
    /// 迁移过程中收集到的非致命错误明细。
    pub errors: Vec<String>,
}

/// 流式边播边存使用的暂存分片文件写入器（Drop 时若未提交则自动删除 `.part` 防止损坏缓存）。
pub struct StagedAudioFile {
    path: PathBuf,
    file: Option<File>,
    written_bytes: u64,
    committed: bool,
}

impl StagedAudioFile {
    /// 追加写入一段网络音频字节到暂存分片文件。
    pub fn write_chunk(&mut self, bytes: &[u8]) -> Result<(), String> {
        if bytes.is_empty() {
            return Ok(());
        }
        let Some(ref mut f) = self.file else {
            return Err("staged audio file already closed".to_string());
        };
        f.write_all(bytes)
            .map_err(|e| format!("write staged cache chunk failed: {e}"))?;
        self.written_bytes = self.written_bytes.saturating_add(bytes.len() as u64);
        Ok(())
    }

    /// 返回当前已写入暂存分片的字节数。
    pub fn bytes_written(&self) -> u64 {
        self.written_bytes
    }

    /// 返回暂存分片路径（供测试或调试核验）。
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn flush_and_take_path(mut self) -> Result<(PathBuf, u64), String> {
        if let Some(mut f) = self.file.take() {
            f.flush()
                .map_err(|e| format!("flush staged cache file failed: {e}"))?;
        }
        self.committed = true;
        Ok((self.path.clone(), self.written_bytes))
    }
}

impl Drop for StagedAudioFile {
    fn drop(&mut self) {
        self.file.take();
        if !self.committed {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// 托管在 Tauri State 中的离线缓存管理器（串行化同目录索引读写，避免并发覆盖）。
#[derive(Clone)]
pub struct OfflineCacheManager {
    root_dir: PathBuf,
    index_lock: Arc<Mutex<()>>,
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
            index_lock: Arc::new(Mutex::new(())),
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
            index_lock: Arc::new(Mutex::new(())),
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

    /// 返回指定缓存条目对应的磁盘明文音频绝对路径。
    ///
    /// # 参数
    /// - `profile_id`：远端 Profile ID
    /// - `entry`：缓存条目
    ///
    /// # 返回值
    /// - `PathBuf`：音频文件绝对路径
    pub fn entry_audio_path(&self, profile_id: &str, entry: &OfflineTrackEntry) -> PathBuf {
        self.profile_dir(profile_id).join(&entry.audio_rel_path)
    }

    /// 按 `profile_id` 与 `song_id` 检索本地有效缓存音频：
    /// - 严格校验磁盘音频文件真实存在（缺失文件不误判为命中）；
    /// - 命中后刷新 `last_accessed_ms` 并持久化以维护 Auto LRU 热度顺序。
    ///
    /// # 参数
    /// - `profile_id`：远端 Profile ID
    /// - `song_id`：远端歌曲 ID
    ///
    /// # 返回值
    /// - `Option<OfflineTrackEntry>`：命中且磁盘文件存在时返回更新后的缓存条目
    pub fn find_cached_audio(&self, profile_id: &str, song_id: i64) -> Option<OfflineTrackEntry> {
        self.find_cached_audio_with_path(profile_id, song_id, None)
            .map(|(entry, _)| entry)
    }

    /// 按 `profile_id` 与 `song_id` 检索本地有效缓存音频并返回磁盘绝对路径（可选优先匹配指定音质档位）。
    ///
    /// 命中优先级：匹配 `preferred_quality` > 原档无损 > 更高音质档位 > Pinned > 最近访问时间。
    /// 命中后会刷新 `last_accessed_ms` 并写回索引。
    ///
    /// # 参数
    /// - `profile_id`：远端 Profile ID
    /// - `song_id`：远端歌曲 ID
    /// - `preferred_quality`：可选期望音质档位
    ///
    /// # 返回值
    /// - `Option<(OfflineTrackEntry, PathBuf)>`：命中条目与对应明文音频绝对路径
    pub fn find_cached_audio_with_path(
        &self,
        profile_id: &str,
        song_id: i64,
        preferred_quality: Option<OfflineCacheQuality>,
    ) -> Option<(OfflineTrackEntry, PathBuf)> {
        let _guard = self.index_lock.lock().ok()?;
        let dir = self.profile_dir(profile_id);
        let mut index = self.load_index(profile_id);

        let best_idx = index
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| t.song_id == song_id && dir.join(&t.audio_rel_path).is_file())
            .max_by_key(|(_, t)| {
                let quality_match = preferred_quality.is_some_and(|q| t.quality == q);
                let lossless = is_entry_lossless(t);
                let quality_rank: u8 = match t.quality {
                    OfflineCacheQuality::Original => 4,
                    OfflineCacheQuality::High => 3,
                    OfflineCacheQuality::Balanced => 2,
                    OfflineCacheQuality::Saver => 1,
                };
                (
                    quality_match,
                    lossless,
                    quality_rank,
                    t.pinned,
                    t.last_accessed_ms,
                )
            })
            .map(|(idx, _)| idx)?;

        let now = unix_now_ms();
        let max_ts = index
            .tracks
            .iter()
            .map(|t| t.last_accessed_ms)
            .max()
            .unwrap_or(0);
        let track = &mut index.tracks[best_idx];
        track.last_accessed_ms = now.max(max_ts.saturating_add(1));
        let entry = track.clone();
        let full_path = dir.join(&entry.audio_rel_path);
        let _ = self.save_index(profile_id, &index);
        Some((entry, full_path))
    }

    /// 为流式边播边存创建一个同目录 `.part` 暂存文件写入器。
    ///
    /// 若流中断或被取消，释放 `StagedAudioFile` 时会自动删除 `.part` 临时文件，绝不污染缓存池。
    ///
    /// # 参数
    /// - `profile_id`：远端 Profile ID
    ///
    /// # 返回值
    /// - `Result<StagedAudioFile, String>`：暂存分片写入器
    pub fn begin_staged_audio(&self, profile_id: &str) -> Result<StagedAudioFile, String> {
        static STAGE_SEQ: AtomicU64 = AtomicU64::new(0);
        let audio_dir = self.profile_dir(profile_id).join("audio");
        fs::create_dir_all(&audio_dir)
            .map_err(|e| format!("create audio cache dir failed: {e}"))?;
        let seq = STAGE_SEQ.fetch_add(1, Ordering::Relaxed);
        let part_path = audio_dir.join(format!(".stream-{}-{seq}.part", std::process::id()));
        let file = File::create(&part_path)
            .map_err(|e| format!("create staged cache file failed: {e}"))?;
        Ok(StagedAudioFile {
            path: part_path,
            file: Some(file),
            written_bytes: 0,
            committed: false,
        })
    }

    /// 在远端流完整到达 EOF 后，将 `.part` 暂存文件原子提交入三件套缓存池并执行 Auto LRU 淘汰。
    ///
    /// # 参数
    /// - `profile_id`：远端 Profile ID
    /// - `max_auto_cache_bytes`：Auto LRU 容量上限
    /// - `req`：曲目元数据与固定标记（边播边存默认 `pinned: false`）
    /// - `quality`：音质档位
    /// - `format`：目标封装格式
    /// - `audio_ext`：探测出的真实音频扩展名
    /// - `staged`：已完成完整写入的暂存分片
    /// - `artwork`：可选 `(扩展名, 图片字节)`
    /// - `lyrics`：可选 `(扩展名, 歌词原文)`
    ///
    /// # 返回值
    /// - `Result<OfflineTrackEntry, String>`：入池后的缓存条目
    #[allow(clippy::too_many_arguments)]
    pub fn commit_staged_audio(
        &self,
        profile_id: &str,
        max_auto_cache_bytes: u64,
        req: &CacheTrackRequest,
        quality: OfflineCacheQuality,
        format: OfflineCacheFormat,
        audio_ext: &str,
        staged: StagedAudioFile,
        artwork: Option<(&str, &[u8])>,
        lyrics: Option<(&str, &str)>,
    ) -> Result<OfflineTrackEntry, String> {
        let (part_path, written_bytes) = staged.flush_and_take_path()?;
        if written_bytes == 0 {
            let _ = fs::remove_file(&part_path);
            return Err("cannot commit empty staged audio stream".to_string());
        }

        let commit_res = (|| -> Result<OfflineTrackEntry, String> {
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
            let dest_audio = dir.join(&audio_rel_path);

            if fs::rename(&part_path, &dest_audio).is_err() {
                fs::copy(&part_path, &dest_audio)
                    .map_err(|e| format!("commit staged audio copy failed: {e}"))?;
                let _ = fs::remove_file(&part_path);
            }

            let artwork_rel_path = store_dedup_artwork(&dir, artwork)?;
            let lyrics_rel_path = store_sidecar_lyrics(&dir, &audio_hash, lyrics)?;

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
                audio_bytes: written_bytes,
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
        })();

        if commit_res.is_err() {
            let _ = fs::remove_file(&part_path);
        }
        commit_res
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
        let artwork_rel_path = store_dedup_artwork(&dir, artwork)?;

        // 歌词按 audio_hash 独立保存（原样保留 .lrc/.ttml/.yrc/.qrc 等扩展名）
        let lyrics_rel_path = store_sidecar_lyrics(&dir, &audio_hash, lyrics)?;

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

    /// 显式将远端离线缓存（按范围与落地方式）迁移到本地音乐曲库目录，生成标准的
    /// `target_dir/<Artist>/<Album>/<Track>.<ext>` 结构及伴生 `cover.<ext>` / 歌词文件。
    ///
    /// - 严格过滤路径穿越字符并避免文件名冲突覆盖；
    /// - `Hardlink` 模式在跨分区（`EXDEV`）或文件系统不支持硬链接时自动回退为安全复制；
    /// - `Move` 模式成功迁出后同步清理缓存台账与不再被引用的封面/歌词；
    /// - 准确统计 `lossless_count`（原档无损）与 `transcoded_count`（转码副本）。
    ///
    /// # 参数
    /// - `req`：迁移范围、落地方式与目标目录配置
    ///
    /// # 返回值
    /// - `Result<OfflineMigrationReport, String>`：迁移结果汇总报告
    pub fn migrate_cache_to_local(
        &self,
        req: &MigrateOfflineCacheRequest,
    ) -> Result<OfflineMigrationReport, String> {
        let target_raw = req.target_dir.trim();
        if target_raw.is_empty() {
            return Err("target_dir cannot be empty".to_string());
        }
        let target_root = PathBuf::from(target_raw);
        fs::create_dir_all(&target_root)
            .map_err(|e| format!("create target migration dir failed: {e}"))?;

        let profile_ids = self.resolve_migration_profiles(req.profile_id.as_deref());
        let mut report = OfflineMigrationReport {
            migrated_count: 0,
            skipped_count: 0,
            failed_count: 0,
            lossless_count: 0,
            transcoded_count: 0,
            total_bytes: 0,
            target_dir: target_root.to_string_lossy().into_owned(),
            errors: Vec::new(),
        };

        let mut used_paths: HashSet<PathBuf> = HashSet::new();
        for profile_id in profile_ids {
            let _guard = self
                .index_lock
                .lock()
                .map_err(|_| "offline cache lock poisoned".to_string())?;
            let dir = self.profile_dir(&profile_id);
            let mut index = self.load_index(&profile_id);
            let mut moved_keys: HashSet<String> = HashSet::new();

            for track in &index.tracks {
                if req.scope == OfflineMigrationScope::PinnedOnly && !track.pinned {
                    continue;
                }
                let src_audio = dir.join(&track.audio_rel_path);
                if !src_audio.is_file() {
                    report.failed_count += 1;
                    report.errors.push(format!(
                        "[{}] {} - {}: 缓存音频文件缺失",
                        profile_id, track.artist, track.title
                    ));
                    continue;
                }

                let ext = src_audio
                    .extension()
                    .and_then(|s| s.to_str())
                    .map(|s| sanitize_ext(s, "mp3"))
                    .unwrap_or_else(|| "mp3".to_string());
                let (dest_dir, stem) = build_migration_dest_dir_and_stem(&target_root, track);
                if let Err(err) = fs::create_dir_all(&dest_dir) {
                    report.failed_count += 1;
                    report.errors.push(format!(
                        "[{}] {} - {}: 创建目标目录失败: {err}",
                        profile_id, track.artist, track.title
                    ));
                    continue;
                }

                match resolve_migration_target_path(&dest_dir, &stem, &ext, &src_audio, &used_paths)
                {
                    MigrationPathDecision::SkipIdentical(existing) => {
                        used_paths.insert(existing);
                        report.skipped_count += 1;
                    }
                    MigrationPathDecision::WriteTo(dest_audio) => {
                        let transfer_res = transfer_audio_file(&src_audio, &dest_audio, req.mode);
                        match transfer_res {
                            Ok(bytes_written) => {
                                copy_migration_sidecars(&dir, track, &dest_dir, &dest_audio);
                                used_paths.insert(dest_audio);
                                report.migrated_count += 1;
                                report.total_bytes =
                                    report.total_bytes.saturating_add(bytes_written);
                                if is_entry_lossless(track) {
                                    report.lossless_count += 1;
                                } else {
                                    report.transcoded_count += 1;
                                }
                                if req.mode == OfflineMigrationMode::Move {
                                    moved_keys.insert(track.cache_key.clone());
                                }
                            }
                            Err(err) => {
                                report.failed_count += 1;
                                report.errors.push(format!(
                                    "[{}] {} - {}: {err}",
                                    profile_id, track.artist, track.title
                                ));
                            }
                        }
                    }
                }
            }

            if !moved_keys.is_empty() {
                index.tracks.retain(|t| !moved_keys.contains(&t.cache_key));
                prune_unreferenced_assets(&dir, &index);
                if let Err(err) = self.save_index(&profile_id, &index) {
                    report
                        .errors
                        .push(format!("[{}] 更新迁移后的缓存索引失败: {err}", profile_id));
                }
            }
        }

        Ok(report)
    }

    /// 异步迁移远端离线缓存到本地曲库：
    /// - 当 `prefer_original_when_online` 为 `true` 且条目为转码副本时，尝试联网拉取远端原档无损落地；
    /// - 离线或远端不可达时自动优雅回退为本地缓存副本迁移，并如实区分 `lossless_count` 与 `transcoded_count`。
    ///
    /// # 参数
    /// - `req`：迁移请求参数
    /// - `profiles`：已配置的远端 Profile 列表（供在线拉取原档无损使用）
    ///
    /// # 返回值
    /// - `Result<OfflineMigrationReport, String>`：迁移汇总报告
    pub async fn migrate_cache_to_local_with_profiles(
        &self,
        req: &MigrateOfflineCacheRequest,
        profiles: &[RemoteServerProfile],
    ) -> Result<OfflineMigrationReport, String> {
        if !req.prefer_original_when_online {
            return self.migrate_cache_to_local(req);
        }

        let target_raw = req.target_dir.trim();
        if target_raw.is_empty() {
            return Err("target_dir cannot be empty".to_string());
        }
        let target_root = PathBuf::from(target_raw);
        fs::create_dir_all(&target_root)
            .map_err(|e| format!("create target migration dir failed: {e}"))?;

        let client = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(6))
            .timeout(std::time::Duration::from_secs(60))
            .build()
            .ok();

        let profile_ids = self.resolve_migration_profiles(req.profile_id.as_deref());
        let mut report = OfflineMigrationReport {
            migrated_count: 0,
            skipped_count: 0,
            failed_count: 0,
            lossless_count: 0,
            transcoded_count: 0,
            total_bytes: 0,
            target_dir: target_root.to_string_lossy().into_owned(),
            errors: Vec::new(),
        };

        let mut used_paths: HashSet<PathBuf> = HashSet::new();
        for profile_id in profile_ids {
            let entries: Vec<OfflineTrackEntry> = {
                let _guard = self
                    .index_lock
                    .lock()
                    .map_err(|_| "offline cache lock poisoned".to_string())?;
                self.load_index(&profile_id)
                    .tracks
                    .into_iter()
                    .filter(|t| req.scope == OfflineMigrationScope::AllCached || t.pinned)
                    .collect()
            };
            let dir = self.profile_dir(&profile_id);
            let remote_profile = profiles
                .iter()
                .find(|p| sanitize_profile_id(&p.id) == sanitize_profile_id(&profile_id));
            let mut moved_keys: HashSet<String> = HashSet::new();

            for track in &entries {
                let src_audio = dir.join(&track.audio_rel_path);
                let (dest_dir, stem) = build_migration_dest_dir_and_stem(&target_root, track);
                if let Err(err) = fs::create_dir_all(&dest_dir) {
                    report.failed_count += 1;
                    report.errors.push(format!(
                        "[{}] {} - {}: 创建目标目录失败: {err}",
                        profile_id, track.artist, track.title
                    ));
                    continue;
                }

                // 对转码副本在联网且存在远端 Profile 时尽力尝试拉取原档无损
                if !is_entry_lossless(track)
                    && let (Some(http), Some(prof)) = (client.as_ref(), remote_profile)
                    && let Some((orig_ext, orig_bytes)) =
                        try_fetch_remote_original(http, prof, track.song_id).await
                {
                    let dest_audio =
                        pick_unique_migration_path(&dest_dir, &stem, &orig_ext, &used_paths);
                    match write_atomic(&dest_audio, &orig_bytes) {
                        Ok(()) => {
                            copy_migration_sidecars(&dir, track, &dest_dir, &dest_audio);
                            used_paths.insert(dest_audio);
                            report.migrated_count += 1;
                            report.lossless_count += 1;
                            report.total_bytes = report
                                .total_bytes
                                .saturating_add(u64::try_from(orig_bytes.len()).unwrap_or(0));
                            if req.mode == OfflineMigrationMode::Move {
                                let _ = fs::remove_file(&src_audio);
                                moved_keys.insert(track.cache_key.clone());
                            }
                            continue;
                        }
                        Err(err) => {
                            report.errors.push(format!(
                                "[{}] {} - {}: 原档写盘失败，回退本地缓存副本 ({err})",
                                profile_id, track.artist, track.title
                            ));
                        }
                    }
                }

                if !src_audio.is_file() {
                    report.failed_count += 1;
                    report.errors.push(format!(
                        "[{}] {} - {}: 缓存音频文件缺失",
                        profile_id, track.artist, track.title
                    ));
                    continue;
                }
                let ext = src_audio
                    .extension()
                    .and_then(|s| s.to_str())
                    .map(|s| sanitize_ext(s, "mp3"))
                    .unwrap_or_else(|| "mp3".to_string());

                match resolve_migration_target_path(&dest_dir, &stem, &ext, &src_audio, &used_paths)
                {
                    MigrationPathDecision::SkipIdentical(existing) => {
                        used_paths.insert(existing);
                        report.skipped_count += 1;
                    }
                    MigrationPathDecision::WriteTo(dest_audio) => {
                        match transfer_audio_file(&src_audio, &dest_audio, req.mode) {
                            Ok(bytes_written) => {
                                copy_migration_sidecars(&dir, track, &dest_dir, &dest_audio);
                                used_paths.insert(dest_audio);
                                report.migrated_count += 1;
                                report.total_bytes =
                                    report.total_bytes.saturating_add(bytes_written);
                                if is_entry_lossless(track) {
                                    report.lossless_count += 1;
                                } else {
                                    report.transcoded_count += 1;
                                }
                                if req.mode == OfflineMigrationMode::Move {
                                    moved_keys.insert(track.cache_key.clone());
                                }
                            }
                            Err(err) => {
                                report.failed_count += 1;
                                report.errors.push(format!(
                                    "[{}] {} - {}: {err}",
                                    profile_id, track.artist, track.title
                                ));
                            }
                        }
                    }
                }
            }

            if !moved_keys.is_empty() {
                let _guard = self
                    .index_lock
                    .lock()
                    .map_err(|_| "offline cache lock poisoned".to_string())?;
                let mut index = self.load_index(&profile_id);
                index.tracks.retain(|t| !moved_keys.contains(&t.cache_key));
                prune_unreferenced_assets(&dir, &index);
                if let Err(err) = self.save_index(&profile_id, &index) {
                    report
                        .errors
                        .push(format!("[{}] 更新迁移后的缓存索引失败: {err}", profile_id));
                }
            }
        }

        Ok(report)
    }

    fn resolve_migration_profiles(&self, profile_id: Option<&str>) -> Vec<String> {
        if let Some(pid) = profile_id.map(str::trim).filter(|s| !s.is_empty()) {
            return vec![sanitize_profile_id(pid)];
        }
        let Ok(entries) = fs::read_dir(&self.root_dir) else {
            return Vec::new();
        };
        let mut ids: Vec<String> = entries
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                if path.is_dir() && path.join("index.json").is_file() {
                    path.file_name()
                        .and_then(|n| n.to_str())
                        .map(str::to_string)
                } else {
                    None
                }
            })
            .collect();
        ids.sort();
        ids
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

/// 判断离线缓存条目是否属于「原档无损（未转码）」副本。
///
/// # 参数
/// - `entry`：离线缓存条目
///
/// # 返回值
/// - `bool`：`Original` 音质且 `Original` 封装时返回 `true`
pub fn is_entry_lossless(entry: &OfflineTrackEntry) -> bool {
    entry.quality == OfflineCacheQuality::Original && entry.format == OfflineCacheFormat::Original
}

/// 尽力拉取远端封面与原样歌词（用于流式边播边存完成后的后台补全；网络异常静默跳过）。
///
/// # 参数
/// - `client`：复用 HTTP 客户端
/// - `artwork_url`：可选封面 URL
/// - `lyrics_url`：可选歌词 API URL
/// - `bearer_token`：可选 Bearer 鉴权令牌
///
/// # 返回值
/// - `(Option<(String, Vec<u8>)>, Option<(String, String)>)`：封面 `(扩展名, 字节)` 与歌词 `(格式扩展名, 文本)`
pub async fn fetch_remote_sidecars_best_effort(
    client: &reqwest::Client,
    artwork_url: Option<&str>,
    lyrics_url: Option<&str>,
    bearer_token: Option<&str>,
) -> (Option<(String, Vec<u8>)>, Option<(String, String)>) {
    let token = bearer_token.map(str::trim).filter(|t| !t.is_empty());

    let artwork = if let Some(url) = artwork_url.map(str::trim).filter(|u| !u.is_empty()) {
        let mut req = client.get(url).timeout(std::time::Duration::from_secs(10));
        if let Some(t) = token {
            req = req.bearer_auth(t);
        }
        match req.send().await {
            Ok(resp) if resp.status().is_success() => {
                let ext = detect_image_ext(
                    resp.headers()
                        .get(reqwest::header::CONTENT_TYPE)
                        .and_then(|v| v.to_str().ok()),
                );
                resp.bytes()
                    .await
                    .ok()
                    .filter(|b| !b.is_empty())
                    .map(|b| (ext, b.to_vec()))
            }
            _ => None,
        }
    } else {
        None
    };

    let lyrics = if let Some(url) = lyrics_url.map(str::trim).filter(|u| !u.is_empty()) {
        let mut req = client.get(url).timeout(std::time::Duration::from_secs(10));
        if let Some(t) = token {
            req = req.bearer_auth(t);
        }
        match req.send().await {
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
        }
    } else {
        None
    };

    (artwork, lyrics)
}

fn store_dedup_artwork(
    dir: &Path,
    artwork: Option<(&str, &[u8])>,
) -> Result<Option<String>, String> {
    if let Some((art_ext, art_bytes)) = artwork
        && !art_bytes.is_empty()
    {
        let art_hash = sha256_hex(art_bytes);
        let ext = sanitize_ext(art_ext, "jpg");
        let rel = format!("artwork/{art_hash}.{ext}");
        let full = dir.join(&rel);
        if !full.exists() {
            write_atomic(&full, art_bytes)?;
        }
        Ok(Some(rel))
    } else {
        Ok(None)
    }
}

fn store_sidecar_lyrics(
    dir: &Path,
    audio_hash: &str,
    lyrics: Option<(&str, &str)>,
) -> Result<Option<String>, String> {
    if let Some((lyr_ext, lyr_text)) = lyrics
        && !lyr_text.trim().is_empty()
    {
        let ext = sanitize_ext(lyr_ext, "lrc");
        let rel = format!("lyrics/{audio_hash}.{ext}");
        write_atomic(&dir.join(&rel), lyr_text.as_bytes())?;
        Ok(Some(rel))
    } else {
        Ok(None)
    }
}

async fn try_fetch_remote_original(
    client: &reqwest::Client,
    profile: &RemoteServerProfile,
    song_id: i64,
) -> Option<(String, Vec<u8>)> {
    let url = format!(
        "{}/api/library/songs/{song_id}/stream?quality=original",
        profile.base_url.trim_end_matches('/')
    );
    let mut req = client.get(&url);
    if !profile.token.is_empty() {
        req = req.bearer_auth(&profile.token);
    }
    let resp = req.send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let ext = detect_audio_ext(
        resp.headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        OfflineCacheFormat::Original,
        None,
    );
    let bytes = resp.bytes().await.ok()?;
    if bytes.is_empty() {
        return None;
    }
    Some((ext, bytes.to_vec()))
}

enum MigrationPathDecision {
    SkipIdentical(PathBuf),
    WriteTo(PathBuf),
}

fn build_migration_dest_dir_and_stem(
    target_root: &Path,
    track: &OfflineTrackEntry,
) -> (PathBuf, String) {
    let artist_seg = sanitize_path_segment(&track.artist, "Unknown Artist");
    let album_seg = track
        .album
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| sanitize_path_segment(s, "Unknown Album"));
    let dest_dir = match album_seg {
        Some(album) => target_root.join(artist_seg).join(album),
        None => target_root.join(artist_seg),
    };
    let stem = sanitize_path_segment(&track.title, &format!("track-{}", track.song_id));
    (dest_dir, stem)
}

fn resolve_migration_target_path(
    dest_dir: &Path,
    stem: &str,
    ext: &str,
    src_audio: &Path,
    used_paths: &HashSet<PathBuf>,
) -> MigrationPathDecision {
    let primary = dest_dir.join(format!("{stem}.{ext}"));
    if !used_paths.contains(&primary)
        && primary.is_file()
        && files_are_identical(src_audio, &primary)
    {
        return MigrationPathDecision::SkipIdentical(primary);
    }
    MigrationPathDecision::WriteTo(pick_unique_migration_path(dest_dir, stem, ext, used_paths))
}

fn pick_unique_migration_path(
    dest_dir: &Path,
    stem: &str,
    ext: &str,
    used_paths: &HashSet<PathBuf>,
) -> PathBuf {
    let primary = dest_dir.join(format!("{stem}.{ext}"));
    if !used_paths.contains(&primary) && !primary.exists() {
        return primary;
    }
    for n in 2u32..10_000 {
        let candidate = dest_dir.join(format!("{stem} ({n}).{ext}"));
        if !used_paths.contains(&candidate) && !candidate.exists() {
            return candidate;
        }
    }
    dest_dir.join(format!("{stem}-{}.{}", unix_now_ms(), ext))
}

fn files_are_identical(a: &Path, b: &Path) -> bool {
    let (Ok(ma), Ok(mb)) = (fs::metadata(a), fs::metadata(b)) else {
        return false;
    };
    if ma.len() != mb.len() {
        return false;
    }
    let (Ok(ba), Ok(bb)) = (fs::read(a), fs::read(b)) else {
        return false;
    };
    sha256_hex(&ba) == sha256_hex(&bb)
}

fn transfer_audio_file(src: &Path, dest: &Path, mode: OfflineMigrationMode) -> Result<u64, String> {
    let bytes_len = fs::metadata(src)
        .map(|m| m.len())
        .map_err(|e| format!("read source metadata failed: {e}"))?;
    match mode {
        OfflineMigrationMode::Copy => {
            fs::copy(src, dest).map_err(|e| format!("copy audio failed: {e}"))?;
        }
        OfflineMigrationMode::Hardlink => {
            if fs::hard_link(src, dest).is_err() {
                // 跨分区 EXDEV 或目标文件系统不支持硬链接时自动安全回退为复制
                fs::copy(src, dest).map_err(|e| format!("hardlink fallback copy failed: {e}"))?;
            }
        }
        OfflineMigrationMode::Move => {
            if fs::rename(src, dest).is_err() {
                fs::copy(src, dest).map_err(|e| format!("move fallback copy failed: {e}"))?;
                fs::remove_file(src)
                    .map_err(|e| format!("remove source after move failed: {e}"))?;
            }
        }
    }
    Ok(bytes_len)
}

fn copy_migration_sidecars(
    profile_dir: &Path,
    track: &OfflineTrackEntry,
    dest_dir: &Path,
    dest_audio: &Path,
) {
    // 伴生歌词：与目标音频同干名落盘（不覆盖已存在的用户歌词）
    if let Some(ref lyr_rel) = track.lyrics_rel_path {
        let src_lyr = profile_dir.join(lyr_rel);
        if src_lyr.is_file()
            && let Some(audio_stem) = dest_audio.file_stem().and_then(|s| s.to_str())
        {
            let lyr_ext = src_lyr
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| sanitize_ext(s, "lrc"))
                .unwrap_or_else(|| "lrc".to_string());
            let dest_lyr = dest_dir.join(format!("{audio_stem}.{lyr_ext}"));
            if !dest_lyr.exists() {
                let _ = fs::copy(&src_lyr, &dest_lyr);
            }
        }
    }

    // 伴生封面：落盘为专辑目录下 cover.<ext>（避免重复覆盖）
    if let Some(ref art_rel) = track.artwork_rel_path {
        let src_art = profile_dir.join(art_rel);
        if src_art.is_file() {
            let art_ext = src_art
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| sanitize_ext(s, "jpg"))
                .unwrap_or_else(|| "jpg".to_string());
            let dest_art = dest_dir.join(format!("cover.{art_ext}"));
            if !dest_art.exists() {
                let _ = fs::copy(&src_art, &dest_art);
            }
        }
    }
}

/// 严格清洗单个路径段（艺人/专辑/曲名），杜绝 `..` 路径穿越、目录分隔符与非法文件名字符。
fn sanitize_path_segment(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .trim()
        .replace("..", "_")
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' => '_',
            other if other.is_control() => '_',
            other => other,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches(|c| c == '.' || c == ' ');
    let has_safe_char = trimmed.chars().any(|c| c != '_');
    if trimmed.is_empty() || !has_safe_char {
        fallback.to_string()
    } else {
        trimmed.to_string()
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
