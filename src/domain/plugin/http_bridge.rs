use std::collections::BTreeMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use base64::Engine as _;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::{Client, Method, Url};
use serde::{Deserialize, Serialize};

use super::error::{PluginError, PluginResult};
use super::manifest::PluginManifest;

/// 默认单次 HTTP 桥接响应体上限（8 MiB，防止插件拉取超大响应耗尽内存）。
pub const DEFAULT_MAX_HTTP_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
/// 默认单插件每分钟 HTTP 请求速率上限。
pub const DEFAULT_MAX_REQUESTS_PER_MINUTE: usize = 60;
/// 默认 HTTP 请求超时（8 秒）。
pub const DEFAULT_HTTP_TIMEOUT_MS: u64 = 8_000;

/// 宿主机受控 HTTP 桥接安全策略。
#[derive(Debug, Clone)]
pub struct HttpBridgePolicy {
    /// 是否阻止访问回环地址与私网 IP（生产默认 `true` 防 SSRF；仅本地 mock 测试按需关闭）。
    pub block_private_ips: bool,
    /// 是否允许白名单域名经 DNS 解析到 `198.18.0.0/15`（TUN Fake-IP）；默认 `false`。
    pub allow_fake_ip_proxy: bool,
    /// 可选显式出站代理 URL（如 `http://127.0.0.1:7890`）；留空时默认禁代理直连。
    pub proxy_url: Option<String>,
    /// 单次文本/JSON 响应最大字节数。
    pub max_response_bytes: usize,
    /// 单插件滑动窗口（60s）内最大请求次数。
    pub max_requests_per_minute: usize,
    /// 单次 HTTP 请求超时。
    pub request_timeout: Duration,
}

impl Default for HttpBridgePolicy {
    /// 构造默认生产安全策略。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Self`：默认策略（阻止私网 IP、禁 Fake-IP、禁隐式代理、8 MiB 上限、60 req/min）
    fn default() -> Self {
        Self {
            block_private_ips: true,
            allow_fake_ip_proxy: false,
            proxy_url: None,
            max_response_bytes: DEFAULT_MAX_HTTP_RESPONSE_BYTES,
            max_requests_per_minute: DEFAULT_MAX_REQUESTS_PER_MINUTE,
            request_timeout: Duration::from_millis(DEFAULT_HTTP_TIMEOUT_MS),
        }
    }
}

impl HttpBridgePolicy {
    /// 构造允许本地回环地址的测试策略（仍强制执行 `permissions.domains` 白名单）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Self`：允许访问本机 mock 服务的策略
    pub fn allow_loopback_for_tests() -> Self {
        Self {
            block_private_ips: false,
            ..Self::default()
        }
    }
}

/// 插件侧调用 `melo.http.fetch` 的请求载荷。
#[derive(Debug, Clone, Deserialize)]
pub struct BridgeHttpRequest {
    /// 目标 URL（仅允许 `http` / `https`，且主机须命中 `permissions.domains`）。
    pub url: String,
    /// HTTP 方法（默认 `GET`，仅允许常见安全方法）。
    #[serde(default = "default_method")]
    pub method: String,
    /// 可选自定义请求头。
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    /// 可选请求体字符串（UTF-8）。
    #[serde(default)]
    pub body: Option<String>,
    /// 可选单次超时毫秒（会被宿主机上限截断）。
    #[serde(default)]
    pub timeout_ms: Option<u64>,
    /// 是否以 Base64 返回响应体（适用于二进制数据）。
    #[serde(default)]
    pub response_as_base64: bool,
}

/// 默认 HTTP 方法。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `String`：`"GET"`
fn default_method() -> String {
    "GET".to_string()
}

/// 宿主机返回给插件的 HTTP 响应载荷。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BridgeHttpResponse {
    /// HTTP 状态码。
    pub status: u16,
    /// 状态码是否在 `200..300` 范围内。
    pub ok: bool,
    /// 响应头（键统一小写）。
    pub headers: BTreeMap<String, String>,
    /// 保留全部重复的 `Set-Cookie` 响应头原值（避免同名头被覆盖）。
    #[serde(default)]
    pub set_cookies: Vec<String>,
    /// UTF-8 文本响应体（当 `response_as_base64=false` 时填充）。
    pub body: String,
    /// Base64 响应体（当 `response_as_base64=true` 时填充）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body_base64: Option<String>,
}

/// 经由插件白名单代理抓取到的封面图片载荷与探测尺寸。
#[derive(Debug, Clone)]
pub struct FetchedPluginImage {
    /// 原始图片字节。
    pub bytes: Vec<u8>,
    /// 探测或响应头给出的图片 MIME 类型（如 `image/jpeg`）。
    pub mime: String,
    /// 图片像素宽度（若可解码尺寸）。
    pub width: Option<u32>,
    /// 图片像素高度（若可解码尺寸）。
    pub height: Option<u32>,
}

/// 封面代理内存缓存上限（单插件最多缓存 128 张缩略图，TTL 10 分钟，单张 ≤ 512 KiB）。
const IMAGE_CACHE_MAX_ENTRIES: usize = 128;
const IMAGE_CACHE_TTL_SECS: u64 = 600;
const IMAGE_CACHE_MAX_ENTRY_BYTES: usize = 512 * 1024;

/// 宿主机受控 HTTP 桥接器（绑定单个插件清单与滑动窗口限流器）。
///
/// - `rate_window`：用于插件 JS `melo.http.fetch` 与音频流下载（默认 60 req/min）；
/// - `image_rate_window`：独立用于静态 CDN 封面代理（高配额，避免发现页批量加载封面图饿死业务 API）；
/// - `image_cache`：短时内存缓存，减少往返切换发现页时的重复外链抓取。
pub struct PluginHttpBridge {
    manifest: PluginManifest,
    policy: HttpBridgePolicy,
    client: Client,
    rate_window: Mutex<Vec<Instant>>,
    image_rate_window: Mutex<Vec<Instant>>,
    image_cache: Mutex<std::collections::HashMap<String, (Instant, FetchedPluginImage)>>,
}

impl PluginHttpBridge {
    /// 创建绑定到指定插件清单的受控 HTTP 桥接器。
    ///
    /// # 参数
    /// - `manifest`：插件清单（提供 `permissions.domains` 白名单）
    /// - `policy`：宿主机安全与限流策略
    ///
    /// # 返回值
    /// - `PluginResult<Self>`：初始化后的桥接器
    pub fn new(manifest: PluginManifest, policy: HttpBridgePolicy) -> PluginResult<Self> {
        // 禁止自动跟随重定向，避免攻击者通过 302 跳转到未授权域名或内网地址绕过白名单
        let mut builder = Client::builder();
        let explicit_proxy = policy
            .proxy_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if let Some(proxy_raw) = explicit_proxy {
            let proxy = reqwest::Proxy::all(proxy_raw).map_err(|err| {
                PluginError::Http(format!("invalid plugin proxy_url `{proxy_raw}`: {err}"))
            })?;
            builder = builder.proxy(proxy);
        } else {
            builder = builder.no_proxy();
            // 直连模式下强制让连接器消费已通过 SSRF 校验的解析结果。
            if policy.block_private_ips {
                builder = builder.dns_resolver(PublicResolver {
                    allow_fake_ip_proxy: policy.allow_fake_ip_proxy,
                });
            }
        }
        let client = builder
            .redirect(reqwest::redirect::Policy::none())
            .timeout(policy.request_timeout)
            .user_agent(format!("melo-plugin/{}", manifest.id))
            .build()
            .map_err(|err| PluginError::Http(format!("build_http_client_failed: {err}")))?;

        Ok(Self {
            manifest,
            policy,
            client,
            rate_window: Mutex::new(Vec::new()),
            image_rate_window: Mutex::new(Vec::new()),
            image_cache: Mutex::new(std::collections::HashMap::new()),
        })
    }

    /// 校验目标 URL 是否满足协议、白名单与 SSRF 安全约束。
    ///
    /// # 参数
    /// - `raw_url`：待校验的 URL 字符串
    ///
    /// # 返回值
    /// - `PluginResult<Url>`：通过校验的 `Url`
    pub fn validate_url(&self, raw_url: &str) -> PluginResult<Url> {
        let parsed = Url::parse(raw_url)
            .map_err(|err| PluginError::Permission(format!("invalid plugin url: {err}")))?;
        if !parsed.username().is_empty() || parsed.password().is_some() {
            return Err(PluginError::Permission(
                "URL credentials are forbidden".into(),
            ));
        }
        let scheme = parsed.scheme();
        if scheme != "http" && scheme != "https" {
            return Err(PluginError::Permission(format!(
                "scheme `{scheme}` is forbidden; only http/https allowed"
            )));
        }
        let host = parsed
            .host_str()
            .ok_or_else(|| PluginError::Permission("url missing host".to_string()))?;

        if !self.manifest.is_domain_allowed(host) {
            return Err(PluginError::Permission(format!(
                "domain `{host}` is not in plugin `{}` permissions.domains allowlist",
                self.manifest.id
            )));
        }

        if self.policy.block_private_ips && is_private_or_loopback_host(host) {
            return Err(PluginError::Permission(format!(
                "access to private or loopback host `{host}` is blocked"
            )));
        }

        Ok(parsed)
    }

    /// 执行一次受控 HTTP 请求（给 JS `melo.http.fetch` 调用）。
    ///
    /// # 参数
    /// - `req`：插件构造的 HTTP 请求参数
    ///
    /// # 返回值
    /// - `PluginResult<BridgeHttpResponse>`：响应状态、头与受限大小响应体
    pub async fn fetch(&self, req: BridgeHttpRequest) -> PluginResult<BridgeHttpResponse> {
        self.check_rate_limit()?;
        let url = self.validate_url(&req.url)?;

        let method = Method::from_bytes(req.method.trim().to_ascii_uppercase().as_bytes())
            .map_err(|_| PluginError::Http(format!("invalid http method: {}", req.method)))?;
        if !matches!(
            method,
            Method::GET
                | Method::POST
                | Method::PUT
                | Method::DELETE
                | Method::HEAD
                | Method::PATCH
        ) {
            return Err(PluginError::Permission(format!(
                "http method `{method}` is not allowed"
            )));
        }

        let timeout = req
            .timeout_ms
            .map(Duration::from_millis)
            .map(|d| d.min(self.policy.request_timeout))
            .unwrap_or(self.policy.request_timeout);

        let mut builder = self.client.request(method, url).timeout(timeout);
        validate_headers(&req.headers)?;
        for (key, value) in &req.headers {
            builder = builder.header(key, value);
        }
        if let Some(body) = req.body {
            builder = builder.body(body);
        }

        let resp = builder.send().await.map_err(|err| {
            PluginError::Http(format!("http request failed: {}", err.without_url()))
        })?;

        let status = resp.status();
        let mut headers = BTreeMap::new();
        for (name, val) in resp.headers() {
            if let Ok(text) = val.to_str() {
                headers.insert(name.as_str().to_ascii_lowercase(), text.to_string());
            }
        }
        let set_cookies: Vec<String> = resp
            .headers()
            .get_all(reqwest::header::SET_COOKIE)
            .iter()
            .filter_map(|val| val.to_str().ok().map(str::to_string))
            .collect();

        let bytes = read_limited_bytes(resp, self.policy.max_response_bytes).await?;
        let (body, body_base64) = if req.response_as_base64 {
            (
                String::new(),
                Some(base64::engine::general_purpose::STANDARD.encode(&bytes)),
            )
        } else {
            (String::from_utf8_lossy(&bytes).into_owned(), None)
        };

        Ok(BridgeHttpResponse {
            status: status.as_u16(),
            ok: status.is_success(),
            headers,
            set_cookies,
            body,
            body_base64,
        })
    }

    /// 经由插件域名白名单受控抓取图片字节并嗅探 MIME 与像素尺寸（上限 10 MiB）。
    ///
    /// 用于工作台跨域安全预览封面与下载落盘，避免浏览器直接外链遭遇防盗链或 CORS 失败。
    ///
    /// # 参数
    /// - `raw_url`：封面图片 URL（必须命中该插件 `permissions.domains`）
    /// - `max_bytes`：最大允许字节数（上限截断至 10 MiB）
    ///
    /// # 返回值
    /// - `PluginResult<FetchedPluginImage>`：图片原始字节、MIME 与宽高
    pub async fn fetch_image_bytes(
        &self,
        raw_url: &str,
        max_bytes: usize,
    ) -> PluginResult<FetchedPluginImage> {
        let cap = max_bytes.clamp(1024, 10 * 1024 * 1024);
        // 缓存命中前也必须先校验域名白名单与 SSRF 策略
        let url = self.validate_url(raw_url)?;
        let cache_key = url.as_str().to_string();

        if let Some(cached) = self.get_cached_image(&cache_key)
            && cached.bytes.len() <= cap
        {
            return Ok(cached);
        }

        self.check_image_rate_limit()?;
        let resp = self.open_validated_stream(url, &BTreeMap::new()).await?;
        let header_mime = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(|s| {
                s.split(';')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase()
            })
            .filter(|s| s.starts_with("image/"));
        let bytes = read_limited_bytes(resp, cap).await?;
        let format = image::guess_format(&bytes).ok();
        let mime = format
            .map(|fmt| fmt.to_mime_type().to_string())
            .or(header_mime)
            .ok_or_else(|| PluginError::Http("cover response is not a valid image".to_string()))?;
        let (width, height) = image::ImageReader::new(std::io::Cursor::new(&bytes))
            .with_guessed_format()
            .ok()
            .and_then(|reader| reader.into_dimensions().ok())
            .map(|(w, h)| (Some(w), Some(h)))
            .unwrap_or((None, None));
        let fetched = FetchedPluginImage {
            bytes,
            mime,
            width,
            height,
        };
        self.put_cached_image(cache_key, &fetched);
        Ok(fetched)
    }

    /// 获取已校验通过 URL 的二进制响应流（供音频缓存下载使用）。
    ///
    /// # 参数
    /// - `raw_url`：目标资源 URL（必须命中插件域名白名单）
    /// - `headers`：附加 HTTP 请求头
    ///
    /// # 返回值
    /// - `PluginResult<reqwest::Response>`：已建立连接的 HTTP 响应流
    pub async fn open_allowed_stream(
        &self,
        raw_url: &str,
        headers: &BTreeMap<String, String>,
    ) -> PluginResult<reqwest::Response> {
        self.check_rate_limit()?;
        let url = self.validate_url(raw_url)?;
        self.open_validated_stream(url, headers).await
    }

    async fn open_validated_stream(
        &self,
        url: Url,
        headers: &BTreeMap<String, String>,
    ) -> PluginResult<reqwest::Response> {
        let mut builder = self.client.get(url);
        validate_headers(headers)?;
        for (k, v) in headers {
            builder = builder.header(k, v);
        }
        let resp = builder.send().await.map_err(|err| {
            PluginError::Http(format!("stream request failed: {}", err.without_url()))
        })?;
        if !resp.status().is_success() {
            return Err(PluginError::Http(format!(
                "upstream returned status {}",
                resp.status()
            )));
        }
        Ok(resp)
    }

    fn check_image_rate_limit(&self) -> PluginResult<()> {
        let image_limit = self
            .policy
            .max_requests_per_minute
            .saturating_mul(8)
            .max(300);
        let mut guard = self
            .image_rate_window
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let now = Instant::now();
        let cutoff = now.checked_sub(Duration::from_secs(60)).unwrap_or(now);
        guard.retain(|ts| *ts >= cutoff);
        if guard.len() >= image_limit {
            return Err(PluginError::Permission(format!(
                "plugin `{}` exceeded image proxy rate limit ({image_limit} req/min)",
                self.manifest.id
            )));
        }
        guard.push(now);
        Ok(())
    }

    fn get_cached_image(&self, key: &str) -> Option<FetchedPluginImage> {
        let now = Instant::now();
        let ttl = Duration::from_secs(IMAGE_CACHE_TTL_SECS);
        let mut guard = self
            .image_cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some((inserted_at, img)) = guard.get(key) {
            if now.duration_since(*inserted_at) <= ttl {
                return Some(img.clone());
            }
            guard.remove(key);
        }
        None
    }

    fn put_cached_image(&self, key: String, img: &FetchedPluginImage) {
        if img.bytes.len() > IMAGE_CACHE_MAX_ENTRY_BYTES {
            return;
        }
        let now = Instant::now();
        let ttl = Duration::from_secs(IMAGE_CACHE_TTL_SECS);
        let mut guard = self
            .image_cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.retain(|_, (ts, _)| now.duration_since(*ts) <= ttl);
        if guard.len() >= IMAGE_CACHE_MAX_ENTRIES
            && let Some(oldest_key) = guard
                .iter()
                .min_by_key(|(_, (ts, _))| *ts)
                .map(|(k, _)| k.clone())
        {
            guard.remove(&oldest_key);
        }
        guard.insert(key, (now, img.clone()));
    }

    /// 检查并记录滑动 60 秒窗口内的请求频率限制。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `PluginResult<()>`：未超限返回 `Ok(())`
    fn check_rate_limit(&self) -> PluginResult<()> {
        let mut guard = self
            .rate_window
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let now = Instant::now();
        let cutoff = now.checked_sub(Duration::from_secs(60)).unwrap_or(now);
        guard.retain(|ts| *ts >= cutoff);
        if guard.len() >= self.policy.max_requests_per_minute {
            return Err(PluginError::Permission(format!(
                "plugin `{}` exceeded rate limit ({} req/min)",
                self.manifest.id, self.policy.max_requests_per_minute
            )));
        }
        guard.push(now);
        Ok(())
    }
}

/// 以流式上限读取 HTTP 响应体，防止超限响应造成内存膨胀。
///
/// # 参数
/// - `resp`：`reqwest::Response`
/// - `max_bytes`：最大允许字节数
///
/// # 返回值
/// - `PluginResult<Vec<u8>>`：完整响应字节
async fn read_limited_bytes(
    mut resp: reqwest::Response,
    max_bytes: usize,
) -> PluginResult<Vec<u8>> {
    if let Some(len) = resp.content_length()
        && len as usize > max_bytes
    {
        return Err(PluginError::Http(format!(
            "response content-length {len} exceeds limit {max_bytes}"
        )));
    }
    let mut buf = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|err| PluginError::Http(format!("read response chunk failed: {err}")))?
    {
        if buf.len().saturating_add(chunk.len()) > max_bytes {
            return Err(PluginError::Http(format!(
                "response body exceeds limit {max_bytes} bytes"
            )));
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

/// 判断主机名是否指向回环或常见私网 IP（基础 SSRF 防护）。
///
/// # 参数
/// - `host`：URL 解析出的主机名（IPv6 可能含方括号）
///
/// # 返回值
/// - `bool`：属于回环或私网返回 `true`
fn is_private_or_loopback_host(host: &str) -> bool {
    let clean = host
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_ascii_lowercase();
    if clean == "localhost" || clean.ends_with(".localhost") || clean.ends_with(".local") {
        return true;
    }
    clean
        .parse::<IpAddr>()
        .is_ok_and(|ip| !is_public_destination(ip))
}

/// 仅允许常规公网单播目的地；映射地址与 IPv4 字面量遵循同一个规则。
pub(super) fn is_public_destination(ip: IpAddr) -> bool {
    is_public_destination_with_options(ip, false)
}

/// 校验目标 IP 是否为公网单播地址（可选放行 `198.18.0.0/15` TUN Fake-IP 代理段）。
pub(super) fn is_public_destination_with_options(ip: IpAddr, allow_fake_ip_proxy: bool) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            let is_fake_ip_range = a == 198 && matches!(b, 18 | 19);
            if allow_fake_ip_proxy && is_fake_ip_range {
                return true;
            }
            !(ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_documentation()
                || a == 0
                || a >= 224
                || (a == 100 && (64..=127).contains(&b))
                || (a == 192 && matches!((b, c), (0, 0) | (88, 99)))
                || is_fake_ip_range)
        }
        IpAddr::V6(ip) => {
            let [a, b, ..] = ip.segments();
            // 限制到 2000::/3，并排除特殊分配、文档及 6to4。
            (0x2000..0x4000).contains(&a)
                && a != 0x2002
                && !(a == 0x2001 && (b < 0x200 || b == 0xdb8))
                && !(a == 0x3fff && b < 0x1000)
        }
    }
}

struct PublicResolver {
    allow_fake_ip_proxy: bool,
}

impl Resolve for PublicResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let allow_fake_ip_proxy = self.allow_fake_ip_proxy;
        Box::pin(async move {
            let addrs: Vec<_> = tokio::net::lookup_host((name.as_str(), 0)).await?.collect();
            if addrs.is_empty()
                || addrs
                    .iter()
                    .any(|addr| !is_public_destination_with_options(addr.ip(), allow_fake_ip_proxy))
            {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "non-public plugin destination",
                )
                .into());
            }
            Ok(Box::new(addrs.into_iter()) as Addrs)
        })
    }
}

fn validate_headers(headers: &BTreeMap<String, String>) -> PluginResult<()> {
    for name in headers.keys() {
        if matches!(
            name.to_ascii_lowercase().as_str(),
            "host"
                | "connection"
                | "content-length"
                | "transfer-encoding"
                | "upgrade"
                | "proxy-authorization"
                | "proxy-connection"
                | "forwarded"
                | "x-forwarded-host"
        ) {
            return Err(PluginError::Permission(format!(
                "forbidden request header: {name}"
            )));
        }
    }
    Ok(())
}
