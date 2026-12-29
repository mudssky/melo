//! 轻量 TUI 遥控器状态模型：正在播放 + 音频规格徽标 + 同步歌词 + 队列 + 模糊搜歌。

use crate::core::model::player::PlayerSnapshot;
use crate::core::model::track_content::LyricLine;
use crate::domain::player::audio_engine::AudioEngineStatus;
use crate::tui::client::SearchHit;

/// 极简遥控器的三个核心工作标签页。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RemoteTab {
    /// 实时同步歌词视图。
    #[default]
    Lyrics,
    /// 播放队列视图。
    Queue,
    /// 快速模糊搜歌切歌视图。
    Search,
}

impl RemoteTab {
    /// 循环切换到下一个标签页。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Self`：下一个标签页
    pub const fn next(self) -> Self {
        match self {
            Self::Lyrics => Self::Queue,
            Self::Queue => Self::Search,
            Self::Search => Self::Lyrics,
        }
    }

    /// 返回标签页中文标题。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `&'static str`：标题文案
    pub const fn label(self) -> &'static str {
        match self {
            Self::Lyrics => "歌词",
            Self::Queue => "队列",
            Self::Search => "搜歌",
        }
    }
}

/// 声明式 TUI 遥控器的完整视图状态。
#[derive(Debug, Clone, Default)]
pub struct RemoteTuiState {
    /// 当前激活标签页。
    pub tab: RemoteTab,
    /// 最新播放器状态快照。
    pub player: PlayerSnapshot,
    /// 纯 Rust 音频引擎状态（采样率/位深/独占模式/输出设备）。
    pub audio: AudioEngineStatus,
    /// 当前歌曲已加载的时间轴歌词。
    pub timed_lyrics: Vec<LyricLine>,
    /// 纯文本歌词兜底。
    pub plain_lyrics: Option<String>,
    /// 当前歌词对应的歌曲 ID（用于避免重复拉取）。
    pub lyrics_song_id: Option<i64>,
    /// 队列视图高亮索引。
    pub queue_cursor: usize,
    /// 搜歌输入关键字。
    pub search_query: String,
    /// 搜歌输入是否处于编辑态。
    pub search_input_active: bool,
    /// 搜歌结果列表。
    pub search_hits: Vec<SearchHit>,
    /// 搜歌结果高亮索引。
    pub search_cursor: usize,
    /// 可选来源标签或启动提示。
    pub notice: Option<String>,
    /// 是否显示底栏快捷键提示。
    pub show_footer_hints: bool,
}

impl RemoteTuiState {
    /// 格式化紧凑音频规格徽标（如 `FLAC 24-bit/96.0kHz · Exclusive`）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `String`：音频规格徽标文本
    pub fn audio_spec_badge(&self) -> String {
        let mode = if self.audio.exclusive_active {
            "Exclusive"
        } else if self.audio.exclusive_mode {
            "Exclusive (Pending)"
        } else if self.audio.resampled {
            "Shared · Resampled"
        } else {
            "Shared · Bit-Match"
        };

        if let Some(spec) = &self.audio.source_spec {
            let codec = spec.codec.to_ascii_uppercase();
            let khz = f64::from(spec.sample_rate) / 1000.0;
            let rate = if spec.sample_rate.is_multiple_of(1000) {
                format!("{:.0}kHz", khz)
            } else {
                format!("{:.1}kHz", khz)
            };
            match spec.bit_depth {
                Some(bits) if bits > 0 => format!("{codec} {bits}-bit/{rate} · {mode}"),
                _ => format!("{codec} {rate} · {mode}"),
            }
        } else {
            format!("Native Audio · {mode}")
        }
    }

    /// 计算当前播放位置对应的同步歌词激活行索引。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Option<usize>`：激活的时间轴歌词行索引
    pub fn active_lyric_index(&self) -> Option<usize> {
        if self.timed_lyrics.is_empty() {
            return None;
        }
        let pos = self.player.position_seconds.unwrap_or(0.0).max(0.0);
        let mut active = 0usize;
        for (idx, line) in self.timed_lyrics.iter().enumerate() {
            if line.timestamp_seconds <= pos + 0.15 {
                active = idx;
            } else {
                break;
            }
        }
        Some(active)
    }

    /// 生成以当前歌词行为中心的紧凑窗口切片（`(索引, 是否高亮, 歌词文本)`）。
    ///
    /// # 参数
    /// - `max_lines`：窗口最多显示行数
    ///
    /// # 返回值
    /// - `Vec<(usize, bool, String)>`：待渲染的歌词行列表
    pub fn visible_lyric_window(&self, max_lines: usize) -> Vec<(usize, bool, String)> {
        let cap = max_lines.max(1);
        if !self.timed_lyrics.is_empty() {
            let active = self.active_lyric_index().unwrap_or(0);
            let half = cap / 2;
            let max_start = self.timed_lyrics.len().saturating_sub(cap);
            let start = active.saturating_sub(half).min(max_start);
            let end = (start + cap).min(self.timed_lyrics.len());
            return (start..end)
                .map(|idx| (idx, idx == active, self.timed_lyrics[idx].text.clone()))
                .collect();
        }
        if let Some(plain) = &self.plain_lyrics {
            return plain
                .lines()
                .filter(|line| !line.trim().is_empty())
                .take(cap)
                .enumerate()
                .map(|(idx, line)| (idx, false, line.to_string()))
                .collect();
        }
        Vec::new()
    }

    /// 按输入关键字对本地搜歌结果做二次模糊高亮过滤（大小写不敏感子序列/子串匹配）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Vec<&SearchHit>`：排序后的匹配结果
    pub fn filtered_search_hits(&self) -> Vec<&SearchHit> {
        let needle = self.search_query.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return self.search_hits.iter().collect();
        }
        self.search_hits
            .iter()
            .filter(|hit| {
                let haystack = format!(
                    "{} {} {}",
                    hit.title,
                    hit.artist.as_deref().unwrap_or_default(),
                    hit.album.as_deref().unwrap_or_default()
                )
                .to_ascii_lowercase();
                haystack.contains(&needle) || fuzzy_subsequence_match(&haystack, &needle)
            })
            .collect()
    }

    /// 将当前状态渲染为紧凑纯文本摘要（非 TTY 管道模式友好输出）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `String`：单屏精简文本摘要
    pub fn render_plain_summary(&self) -> String {
        let title = self
            .player
            .current_song
            .as_ref()
            .map(|s| s.title.as_str())
            .unwrap_or("(idle)");
        let state = if self.player.playback_state.is_empty() {
            "stopped"
        } else {
            self.player.playback_state.as_str()
        };
        let pos = format_mmss(self.player.position_seconds.unwrap_or(0.0));
        let dur = self
            .player
            .current_song
            .as_ref()
            .and_then(|s| s.duration_seconds)
            .map(format_mmss)
            .unwrap_or_else(|| "--:--".to_string());
        format!(
            "Melo [{state}] {title} ({pos}/{dur}) | Vol {}% | {} | Queue: {}",
            self.player.volume_percent,
            self.audio_spec_badge(),
            self.player.queue_len
        )
    }

    /// 夹紧队列与搜歌光标，防止列表缩短后越界。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - 无
    pub fn clamp_cursors(&mut self) {
        if self.player.queue_preview.is_empty() {
            self.queue_cursor = 0;
        } else {
            self.queue_cursor = self.queue_cursor.min(self.player.queue_preview.len() - 1);
        }
        let filtered_len = self.filtered_search_hits().len();
        if filtered_len == 0 {
            self.search_cursor = 0;
        } else {
            self.search_cursor = self.search_cursor.min(filtered_len - 1);
        }
    }
}

/// 格式化秒数为 `mm:ss`。
///
/// # 参数
/// - `seconds`：秒数
///
/// # 返回值
/// - `String`：`mm:ss` 字符串
pub fn format_mmss(seconds: f64) -> String {
    let total = seconds.max(0.0).round() as u64;
    let mins = total / 60;
    let secs = total % 60;
    format!("{mins:02}:{secs:02}")
}

/// 构造定宽 Unicode 进度条。
///
/// # 参数
/// - `position`：当前位置（秒）
/// - `duration`：总时长（秒）
/// - `width`：进度条字符宽度
///
/// # 返回值
/// - `String`：进度条字符串
pub fn render_progress_bar(position: f64, duration: Option<f64>, width: usize) -> String {
    let width = width.max(8);
    let ratio = match duration {
        Some(total) if total > 0.0 => (position / total).clamp(0.0, 1.0),
        _ => 0.0,
    };
    let filled = ((width as f64) * ratio).round() as usize;
    let filled = filled.min(width);
    let empty = width.saturating_sub(filled);
    format!("{}{}", "━".repeat(filled), "─".repeat(empty))
}

/// 判断 `needle` 是否按顺序出现在 `haystack` 中（轻量模糊匹配）。
///
/// # 参数
/// - `haystack`：归一化候选字符串
/// - `needle`：归一化查询串
///
/// # 返回值
/// - `bool`：匹配返回 `true`
fn fuzzy_subsequence_match(haystack: &str, needle: &str) -> bool {
    let mut chars = haystack.chars();
    for target in needle.chars() {
        if target.is_whitespace() {
            continue;
        }
        if !chars.any(|ch| ch == target) {
            return false;
        }
    }
    true
}
