use async_trait::async_trait;
use serde::Deserialize;

use crate::core::config::settings::LrclibProviderSettings;
use crate::core::error::{MeloError, MeloResult};
use crate::domain::library::lyrics::provider::{LyricsFetchResult, LyricsProvider};
use crate::domain::library::metadata::LyricsSourceKind;

/// lrclib.net 公共 API 实现。
#[derive(Debug, Clone)]
pub struct LrclibProvider {
    /// API 根地址。
    base_url: String,
    /// 是否记录调用日志。
    log_calls: bool,
    /// HTTP 客户端。
    client: reqwest::Client,
}

impl LrclibProvider {
    /// 从配置构造 provider。
    ///
    /// # 参数
    /// - `settings`：lrclib 配置
    /// - `log_calls`：是否记录调用
    ///
    /// # 返回值
    /// - `Self`：provider 实例
    pub fn from_settings(settings: &LrclibProviderSettings, log_calls: bool) -> Self {
        let timeout = std::time::Duration::from_millis(settings.timeout_ms.max(1));
        let client = reqwest::Client::builder()
            .timeout(timeout)
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            base_url: settings.base_url.trim_end_matches('/').to_string(),
            log_calls,
            client,
        }
    }

    /// 供测试注入自定义客户端与基址。
    ///
    /// # 参数
    /// - `base_url`：API 根地址
    /// - `client`：HTTP 客户端
    /// - `log_calls`：是否记录调用
    ///
    /// # 返回值
    /// - `Self`：provider 实例
    pub fn new_with_client(
        base_url: impl Into<String>,
        client: reqwest::Client,
        log_calls: bool,
    ) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            log_calls,
            client,
        }
    }

    /// 调用 `/api/get` 精确匹配。
    ///
    /// # 参数
    /// - `artist`：艺术家
    /// - `title`：标题
    /// - `duration_seconds`：可选时长
    ///
    /// # 返回值
    /// - `MeloResult<Option<LyricsFetchResult>>`：命中结果
    async fn get_exact(
        &self,
        artist: &str,
        title: &str,
        duration_seconds: Option<f64>,
    ) -> MeloResult<Option<LyricsFetchResult>> {
        let mut url = reqwest::Url::parse(&format!("{}/api/get", self.base_url))
            .map_err(|err| MeloError::Message(err.to_string()))?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("artist_name", artist);
            pairs.append_pair("track_name", title);
            if let Some(duration) = duration_seconds {
                pairs.append_pair("duration", &(duration.round() as i64).to_string());
            }
        }

        self.request_lyrics(url).await
    }

    /// 调用 `/api/search` 模糊匹配后取第一条。
    ///
    /// # 参数
    /// - `artist`：艺术家
    /// - `title`：标题
    ///
    /// # 返回值
    /// - `MeloResult<Option<LyricsFetchResult>>`：命中结果
    async fn search_first(
        &self,
        artist: &str,
        title: &str,
    ) -> MeloResult<Option<LyricsFetchResult>> {
        let mut url = reqwest::Url::parse(&format!("{}/api/search", self.base_url))
            .map_err(|err| MeloError::Message(err.to_string()))?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("artist_name", artist);
            pairs.append_pair("track_name", title);
        }

        if self.log_calls {
            tracing::info!(url = %url, "lrclib search");
        }

        let response = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        if !response.status().is_success() {
            return Ok(None);
        }

        let payload: Vec<LrclibTrackPayload> = response
            .json()
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        Ok(payload.into_iter().next().and_then(Self::map_payload))
    }

    /// 发送 GET 并解析单条歌词响应。
    ///
    /// # 参数
    /// - `url`：完整请求 URL
    ///
    /// # 返回值
    /// - `MeloResult<Option<LyricsFetchResult>>`：命中结果
    async fn request_lyrics(&self, url: reqwest::Url) -> MeloResult<Option<LyricsFetchResult>> {
        if self.log_calls {
            tracing::info!(url = %url, "lrclib get");
        }

        let response = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !response.status().is_success() {
            return Err(MeloError::Message(format!(
                "lrclib status {}",
                response.status()
            )));
        }

        let payload: LrclibTrackPayload = response
            .json()
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(Self::map_payload(payload))
    }

    /// 将 API 载荷映射为统一结果。
    ///
    /// # 参数
    /// - `payload`：lrclib 单条响应
    ///
    /// # 返回值
    /// - `Option<LyricsFetchResult>`：有效歌词时返回
    fn map_payload(payload: LrclibTrackPayload) -> Option<LyricsFetchResult> {
        let plain = payload
            .plain_lyrics
            .map(|text| text.trim().to_string())
            .filter(|text| !text.is_empty());
        let synced_lrc = payload
            .synced_lyrics
            .map(|text| text.trim().to_string())
            .filter(|text| !text.is_empty());

        if plain.is_none() && synced_lrc.is_none() {
            return None;
        }

        Some(LyricsFetchResult {
            plain,
            synced_lrc,
            source_kind: LyricsSourceKind::Provider,
            source_name: "lrclib".to_string(),
        })
    }
}

#[async_trait]
impl LyricsProvider for LrclibProvider {
    fn name(&self) -> &'static str {
        "lrclib"
    }

    async fn fetch(
        &self,
        artist: &str,
        title: &str,
        duration_seconds: Option<f64>,
    ) -> MeloResult<Option<LyricsFetchResult>> {
        let artist = artist.trim();
        let title = title.trim();
        if title.is_empty() {
            return Ok(None);
        }

        if let Some(result) = self.get_exact(artist, title, duration_seconds).await? {
            return Ok(Some(result));
        }

        // 精确匹配失败时回退搜索；默认仍受配置总开关约束。
        self.search_first(artist, title).await
    }
}

/// lrclib 单条曲目响应。
#[derive(Debug, Deserialize)]
struct LrclibTrackPayload {
    #[serde(rename = "plainLyrics", default)]
    plain_lyrics: Option<String>,
    #[serde(rename = "syncedLyrics", default)]
    synced_lyrics: Option<String>,
}
