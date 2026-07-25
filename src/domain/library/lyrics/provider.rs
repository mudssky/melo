use async_trait::async_trait;

use crate::core::config::settings::Settings;
use crate::core::error::MeloResult;
use crate::domain::library::lyrics::lrclib::LrclibProvider;
use crate::domain::library::metadata::LyricsSourceKind;

/// 在线歌词抓取结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LyricsFetchResult {
    /// 纯文本歌词。
    pub plain: Option<String>,
    /// 同步 LRC 原文（优先用于时间轴）。
    pub synced_lrc: Option<String>,
    /// 来源类型。
    pub source_kind: LyricsSourceKind,
    /// 来源标识（如 `lrclib`）。
    pub source_name: String,
}

impl LyricsFetchResult {
    /// 选择用于持久化的原始歌词文本（优先 LRC）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Option<String>`：可写入 `songs.lyrics` 的文本
    pub fn preferred_raw_text(&self) -> Option<String> {
        self.synced_lrc
            .clone()
            .or_else(|| self.plain.clone())
            .filter(|text| !text.trim().is_empty())
    }

    /// 推断歌词格式。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `String`：`lrc` 或 `plain`
    pub fn format(&self) -> String {
        if self
            .synced_lrc
            .as_ref()
            .is_some_and(|text| !text.trim().is_empty())
        {
            "lrc".to_string()
        } else {
            "plain".to_string()
        }
    }
}

/// 在线歌词提供者接口。
#[async_trait]
pub trait LyricsProvider: Send + Sync {
    /// 返回 provider 名称。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `&'static str`：稳定标识
    fn name(&self) -> &'static str;

    /// 按曲目元数据抓取歌词。
    ///
    /// # 参数
    /// - `artist`：艺术家
    /// - `title`：标题
    /// - `duration_seconds`：可选时长（秒）
    ///
    /// # 返回值
    /// - `MeloResult<Option<LyricsFetchResult>>`：命中时返回歌词；未命中为 `Ok(None)`
    async fn fetch(
        &self,
        artist: &str,
        title: &str,
        duration_seconds: Option<f64>,
    ) -> MeloResult<Option<LyricsFetchResult>>;
}

/// 根据配置构造已启用的在线歌词 providers。
///
/// 总开关 `library.lyrics.online_enabled` 默认 false；
/// 各 provider 仍需单独 `enabled`。
///
/// # 参数
/// - `settings`：全局配置
///
/// # 返回值
/// - `Vec<Box<dyn LyricsProvider>>`：已启用的 provider 列表
pub fn enabled_providers(settings: &Settings) -> Vec<Box<dyn LyricsProvider>> {
    let lyrics = &settings.library.lyrics;
    if !lyrics.online_enabled {
        return Vec::new();
    }

    let mut providers: Vec<Box<dyn LyricsProvider>> = Vec::new();
    if lyrics.providers.lrclib.enabled {
        providers.push(Box::new(LrclibProvider::from_settings(
            &lyrics.providers.lrclib,
            lyrics.log_provider_calls,
        )));
    }
    providers
}

/// 依次尝试已启用 provider，返回首个命中结果。
///
/// # 参数
/// - `settings`：全局配置
/// - `artist`：艺术家
/// - `title`：标题
/// - `duration_seconds`：可选时长
///
/// # 返回值
/// - `MeloResult<Option<LyricsFetchResult>>`：抓取结果
pub async fn fetch_from_enabled_providers(
    settings: &Settings,
    artist: &str,
    title: &str,
    duration_seconds: Option<f64>,
) -> MeloResult<Option<LyricsFetchResult>> {
    let providers = enabled_providers(settings);
    for provider in providers {
        match provider.fetch(artist, title, duration_seconds).await {
            Ok(Some(result)) => return Ok(Some(result)),
            Ok(None) => continue,
            Err(err) => {
                if settings.library.lyrics.log_provider_calls {
                    tracing::warn!(
                        provider = provider.name(),
                        error = %err,
                        "online lyrics provider failed"
                    );
                }
                continue;
            }
        }
    }
    Ok(None)
}
