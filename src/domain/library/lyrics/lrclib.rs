use std::net::IpAddr;

use async_trait::async_trait;
use reqwest::Url;
use serde::Deserialize;

use crate::core::config::settings::LrclibProviderSettings;
use crate::core::error::{MeloError, MeloResult};
use crate::domain::library::lyrics::provider::{LyricsFetchResult, LyricsProvider};
use crate::domain::library::metadata::LyricsSourceKind;

/// 校验在线歌词 provider 的 base_url（防 SSRF / 奇怪 scheme）。
///
/// 规则：
/// - 仅 `http` / `https`
/// - 禁止 URL 用户名密码
/// - 必须有 host
/// - 字面量 IP 时拒绝非 loopback 的非全局地址（链路本地 / 私网等）
///
/// # 参数
/// - `raw`：配置中的 base_url
///
/// # 返回值
/// - `MeloResult<Url>`：规范化后的根 URL（无尾斜杠 path 可保留）
pub fn validate_lyrics_provider_base_url(raw: &str) -> MeloResult<Url> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(MeloError::Message(
            "lrclib_base_url_empty: configure library.lyrics.providers.lrclib.base_url".to_string(),
        ));
    }
    let url = Url::parse(trimmed)
        .map_err(|err| MeloError::Message(format!("lrclib_base_url_invalid:{err}")))?;
    match url.scheme() {
        "http" | "https" => {}
        other => {
            return Err(MeloError::Message(format!(
                "lrclib_base_url_scheme_denied:{other}"
            )));
        }
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(MeloError::Message(
            "lrclib_base_url_credentials_denied".to_string(),
        ));
    }
    let Some(host) = url.host_str() else {
        return Err(MeloError::Message(
            "lrclib_base_url_host_missing".to_string(),
        ));
    };
    if let Ok(ip) = host.parse::<IpAddr>() {
        if !ip.is_loopback() && is_non_global_ip(ip) {
            return Err(MeloError::Message(format!(
                "lrclib_base_url_private_ip_denied:{host}"
            )));
        }
    }
    Ok(url)
}

/// 判断 IP 是否为非全局可达（私网 / 链路本地 / 未指定等）。
///
/// # 参数
/// - `ip`：IP 地址
///
/// # 返回值
/// - `bool`：非全局时 true
fn is_non_global_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_private() || v4.is_link_local() || v4.is_broadcast() || v4.is_unspecified()
        }
        IpAddr::V6(v6) => v6.is_unique_local() || v6.is_unicast_link_local() || v6.is_unspecified(),
    }
}

/// 确保实际请求 URL 与已校验 base 同源（host/scheme/port），阻断 open redirect/SSRF。
///
/// # 参数
/// - `base`：已校验 base
/// - `request`：即将发出的请求 URL
///
/// # 返回值
/// - `MeloResult<()>`：允许时 Ok
pub fn ensure_request_matches_base(base: &Url, request: &Url) -> MeloResult<()> {
    if request.scheme() != base.scheme() {
        return Err(MeloError::Message(format!(
            "lrclib_ssrf_scheme_mismatch:{}->{}",
            base.scheme(),
            request.scheme()
        )));
    }
    if request.host_str() != base.host_str() {
        return Err(MeloError::Message(format!(
            "lrclib_ssrf_host_mismatch:{}->{}",
            base.host_str().unwrap_or(""),
            request.host_str().unwrap_or("")
        )));
    }
    if request.port_or_known_default() != base.port_or_known_default() {
        return Err(MeloError::Message("lrclib_ssrf_port_mismatch".to_string()));
    }
    Ok(())
}

/// 将 reqwest 错误归类为稳定、可日志的消息（不含堆栈）。
///
/// # 参数
/// - `err`：reqwest 错误
///
/// # 返回值
/// - `MeloError`：分类后的错误
fn map_reqwest_error(err: reqwest::Error) -> MeloError {
    if err.is_timeout() {
        return MeloError::Message("lrclib_timeout".to_string());
    }
    if err.is_connect() {
        return MeloError::Message(format!("lrclib_connect:{err}"));
    }
    MeloError::Message(format!("lrclib_transport:{err}"))
}

/// lrclib.net 公共 API 实现（官方内置 provider，默认关闭）。
#[derive(Debug, Clone)]
pub struct LrclibProvider {
    /// 已校验的 API 根地址。
    base_url: Url,
    /// 是否记录调用日志。
    log_calls: bool,
    /// HTTP 客户端（禁止自动跟随跨源重定向）。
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
    /// - `Self`：provider 实例；base_url 非法时仍构造但使用占位，fetch 会失败
    pub fn from_settings(settings: &LrclibProviderSettings, log_calls: bool) -> Self {
        let timeout = std::time::Duration::from_millis(settings.timeout_ms.max(1));
        let client = reqwest::Client::builder()
            .timeout(timeout)
            // 不跟随重定向，避免 3xx 跳到内网（SSRF）
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        let base_url = match validate_lyrics_provider_base_url(&settings.base_url) {
            Ok(url) => url,
            Err(err) => {
                if log_calls {
                    tracing::warn!(error = %err, raw = %settings.base_url, "lrclib base_url invalid");
                }
                // 占位 host：fetch 时快速失败，避免误打到默认公网
                Url::parse("https://invalid.lrclib.invalid").expect("static placeholder url")
            }
        };

        Self {
            base_url,
            log_calls,
            client,
        }
    }

    /// 供测试注入自定义客户端与基址（基址仍会校验）。
    ///
    /// # 参数
    /// - `base_url`：API 根地址
    /// - `client`：HTTP 客户端
    /// - `log_calls`：是否记录调用
    ///
    /// # 返回值
    /// - `MeloResult<Self>`：校验失败时 Err
    pub fn try_new_with_client(
        base_url: impl AsRef<str>,
        client: reqwest::Client,
        log_calls: bool,
    ) -> MeloResult<Self> {
        let base_url = validate_lyrics_provider_base_url(base_url.as_ref())?;
        Ok(Self {
            base_url,
            log_calls,
            client,
        })
    }

    /// 供测试注入；**假定** base 已合法（panic 仅测试）。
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
        Self::try_new_with_client(base_url.into(), client, log_calls)
            .expect("new_with_client requires valid base_url")
    }

    /// 在 base 上拼接 API 路径并附带同源校验。
    ///
    /// # 参数
    /// - `path`：如 `/api/get`
    ///
    /// # 返回值
    /// - `MeloResult<Url>`：可请求 URL
    fn build_api_url(&self, path: &str) -> MeloResult<Url> {
        let path = if path.starts_with('/') {
            path.to_string()
        } else {
            format!("/{path}")
        };
        // 以 origin 为根拼接，避免 base path 怪异 join
        let origin = format!(
            "{}://{}{}",
            self.base_url.scheme(),
            self.base_url.host_str().unwrap_or("invalid.lrclib.invalid"),
            self.base_url
                .port()
                .map(|p| format!(":{p}"))
                .unwrap_or_default()
        );
        let joined = Url::parse(&format!("{origin}{path}"))
            .map_err(|err| MeloError::Message(format!("lrclib_url_join:{err}")))?;
        ensure_request_matches_base(&self.base_url, &joined)?;
        Ok(joined)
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
        let mut url = self.build_api_url("/api/get")?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("artist_name", artist);
            pairs.append_pair("track_name", title);
            if let Some(duration) = duration_seconds {
                pairs.append_pair("duration", &(duration.round() as i64).to_string());
            }
        }
        ensure_request_matches_base(&self.base_url, &url)?;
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
        let mut url = self.build_api_url("/api/search")?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("artist_name", artist);
            pairs.append_pair("track_name", title);
        }
        ensure_request_matches_base(&self.base_url, &url)?;

        if self.log_calls {
            tracing::info!(url = %url, "lrclib search");
        }

        let response = self
            .client
            .get(url)
            .send()
            .await
            .map_err(map_reqwest_error)?;

        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !response.status().is_success() {
            // 搜索失败降级为空，不炸整条链路
            if self.log_calls {
                tracing::warn!(status = %response.status(), "lrclib search non-success");
            }
            return Ok(None);
        }

        let payload: Vec<LrclibTrackPayload> = response
            .json()
            .await
            .map_err(|err| MeloError::Message(format!("lrclib_decode:{err}")))?;

        Ok(payload.into_iter().next().and_then(Self::map_payload))
    }

    /// 发送 GET 并解析单条歌词响应。
    ///
    /// # 参数
    /// - `url`：完整请求 URL
    ///
    /// # 返回值
    /// - `MeloResult<Option<LyricsFetchResult>>`：命中结果
    async fn request_lyrics(&self, url: Url) -> MeloResult<Option<LyricsFetchResult>> {
        ensure_request_matches_base(&self.base_url, &url)?;
        if self.log_calls {
            tracing::info!(url = %url, "lrclib get");
        }

        let response = self
            .client
            .get(url)
            .send()
            .await
            .map_err(map_reqwest_error)?;

        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !response.status().is_success() {
            return Err(MeloError::Message(format!(
                "lrclib_http_{}",
                response.status().as_u16()
            )));
        }

        let payload: LrclibTrackPayload = response
            .json()
            .await
            .map_err(|err| MeloError::Message(format!("lrclib_decode:{err}")))?;
        Ok(Self::map_payload(payload))
    }

    /// 将 API 载荷映射为统一结果。
    ///
    /// # 参数
    /// - `payload`：lrclib 单条响应
    ///
    /// # 返回值
    /// - `Option<LyricsFetchResult>`：有效歌词时返回
    pub(crate) fn map_payload(payload: LrclibTrackPayload) -> Option<LyricsFetchResult> {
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
        // 启动时 base 若被置为 invalid 占位，在此快速失败
        if self
            .base_url
            .host_str()
            .is_some_and(|h| h.ends_with("lrclib.invalid"))
        {
            return Err(MeloError::Message(
                "lrclib_base_url_invalid_or_denied".to_string(),
            ));
        }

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
pub(crate) struct LrclibTrackPayload {
    /// 纯文本歌词。
    #[serde(rename = "plainLyrics", default)]
    pub(crate) plain_lyrics: Option<String>,
    /// 同步 LRC 歌词。
    #[serde(rename = "syncedLyrics", default)]
    pub(crate) synced_lyrics: Option<String>,
}
