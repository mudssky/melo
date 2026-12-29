//! TUI 遥控端与 daemon 的轻量 HTTP 客户端封装。

use serde::Deserialize;
use serde_json::json;

use crate::cli::client::ApiClient;
use crate::core::error::MeloResult;
use crate::core::model::player::PlayerSnapshot;
use crate::core::model::track_content::LyricLine;
use crate::core::model::tui::TuiSnapshot;
use crate::domain::player::audio_engine::AudioEngineStatus;

/// 歌词 API 局部响应模型（避免过度耦合 UI 层与完整 DTO）。
#[derive(Debug, Clone, Default, Deserialize)]
struct LyricsApiPayload {
    #[serde(default)]
    timed: Vec<TimedLyricItem>,
    #[serde(default)]
    plain: Option<String>,
}

/// 单行带时间轴歌词条目。
#[derive(Debug, Clone, Deserialize)]
struct TimedLyricItem {
    timestamp_seconds: f64,
    text: String,
}

/// 曲库搜索结果分页精简条目（供 TUI 模糊搜歌切歌使用）。
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SearchHit {
    /// 歌曲 ID。
    pub id: i64,
    /// 曲目标题。
    pub title: String,
    /// 艺人名。
    #[serde(default)]
    pub artist: Option<String>,
    /// 专辑名。
    #[serde(default)]
    pub album: Option<String>,
}

/// 搜索分页响应外壳。
#[derive(Debug, Clone, Default, Deserialize)]
struct SearchPagePayload {
    #[serde(default)]
    items: Vec<SearchHit>,
}

/// 面向声明式 TUI 遥控器的轻量 daemon 客户端。
#[derive(Clone)]
pub struct TuiClient {
    api: ApiClient,
}

impl TuiClient {
    /// 使用 daemon 基础地址构造 TUI 客户端。
    ///
    /// # 参数
    /// - `base_url`：daemon HTTP 基础地址（如 `http://127.0.0.1:38123`）
    ///
    /// # 返回值
    /// - `Self`：就绪的 `TuiClient`
    pub fn new(base_url: String) -> Self {
        Self {
            api: ApiClient::new(base_url),
        }
    }

    /// 拉取最新 TUI 聚合快照（含播放器状态、队列与活跃任务）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<TuiSnapshot>`：聚合快照
    pub async fn next_snapshot(&self) -> MeloResult<TuiSnapshot> {
        self.api.tui_home().await
    }

    /// 拉取纯 Rust 音频引擎当前输出规格与独占模式状态。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<AudioEngineStatus>`：音频引擎状态
    pub async fn audio_status(&self) -> MeloResult<AudioEngineStatus> {
        self.api.get_json("/api/audio/status").await
    }

    /// 拉取指定歌曲的时间轴/纯文本歌词。
    ///
    /// # 参数
    /// - `song_id`：歌曲 ID
    ///
    /// # 返回值
    /// - `MeloResult<(Vec<LyricLine>, Option<String>)>`：时间轴歌词与纯文本兜底
    pub async fn song_lyrics(&self, song_id: i64) -> MeloResult<(Vec<LyricLine>, Option<String>)> {
        let payload: LyricsApiPayload = self
            .api
            .get_json(&format!("/api/library/songs/{song_id}/lyrics"))
            .await?;
        let timed = payload
            .timed
            .into_iter()
            .map(|item| LyricLine {
                timestamp_seconds: item.timestamp_seconds,
                text: item.text,
            })
            .collect();
        Ok((timed, payload.plain))
    }

    /// 在本地曲库中模糊搜索歌曲（供快速搜歌切歌）。
    ///
    /// # 参数
    /// - `query`：搜索关键词（留空时返回曲库首页）
    ///
    /// # 返回值
    /// - `MeloResult<Vec<SearchHit>>`：最多 25 条命中歌曲
    pub async fn search_library(&self, query: &str) -> MeloResult<Vec<SearchHit>> {
        let trimmed = query.trim();
        let path = if trimmed.is_empty() {
            "/api/library/songs?page=1&page_size=25".to_string()
        } else {
            let encoded = percent_encode(trimmed);
            format!("/api/library/search?q={encoded}&page=1&page_size=25")
        };
        let page: SearchPagePayload = self.api.get_json(&path).await?;
        Ok(page.items)
    }

    /// 切换播放/暂停。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：操作后播放器快照
    pub async fn toggle(&self) -> MeloResult<PlayerSnapshot> {
        self.api.post_json("/api/player/toggle").await
    }

    /// 切换下一首。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：操作后播放器快照
    pub async fn next_track(&self) -> MeloResult<PlayerSnapshot> {
        self.api.post_json("/api/player/next").await
    }

    /// 切换上一首。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：操作后播放器快照
    pub async fn prev_track(&self) -> MeloResult<PlayerSnapshot> {
        self.api.post_json("/api/player/prev").await
    }

    /// 调整绝对音量（0..=100）。
    ///
    /// # 参数
    /// - `volume`：目标音量百分比
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：操作后播放器快照
    pub async fn set_volume(&self, volume: u8) -> MeloResult<PlayerSnapshot> {
        self.api.player_volume(volume.min(100)).await
    }

    /// 切换静音状态。
    ///
    /// # 参数
    /// - `currently_muted`：当前是否静音
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：操作后播放器快照
    pub async fn toggle_mute(&self, currently_muted: bool) -> MeloResult<PlayerSnapshot> {
        if currently_muted {
            self.api.player_unmute().await
        } else {
            self.api.player_mute().await
        }
    }

    /// 播放队列中指定索引曲目。
    ///
    /// # 参数
    /// - `index`：队列索引
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：操作后播放器快照
    pub async fn play_queue_index(&self, index: usize) -> MeloResult<PlayerSnapshot> {
        self.api.queue_play_index(index).await
    }

    /// 移除队列中指定索引曲目。
    ///
    /// # 参数
    /// - `index`：队列索引
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：操作后播放器快照
    pub async fn remove_queue_index(&self, index: usize) -> MeloResult<PlayerSnapshot> {
        self.api.queue_remove(index).await
    }

    /// 将指定曲目追加到队列并立即播放。
    ///
    /// # 参数
    /// - `song_id`：曲库歌曲 ID
    ///
    /// # 返回值
    /// - `MeloResult<PlayerSnapshot>`：操作后播放器快照
    pub async fn enqueue_and_play(&self, song_id: i64) -> MeloResult<PlayerSnapshot> {
        let added = self
            .api
            .post_json_with_body("/api/queue/add", json!({ "song_ids": [song_id] }))
            .await?;
        let target_idx = added.queue_len.saturating_sub(1);
        self.api.queue_play_index(target_idx).await
    }
}

/// 对查询参数执行基础百分号编码。
///
/// # 参数
/// - `input`：原始文本
///
/// # 返回值
/// - `String`：URL 安全编码字符串
fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(*byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}
