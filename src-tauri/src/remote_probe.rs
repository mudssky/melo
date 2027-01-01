//! 远端自托管 Melo 服务端连通性、CORS 兼容性与 Bearer Token 鉴权三段式诊断探针。
//!
//! 之所以在 Rust 原生层执行探测，是因为 WebView `fetch()` 在遭遇 CORS 403、自签名 TLS 证书、
//! 连接拒绝或超时时只会抛出笼统的 `Failed to fetch` / `Load failed`，无法告诉用户具体原因。

use std::error::Error;
use std::time::{Duration, Instant};

use reqwest::header::{
    ACCESS_CONTROL_ALLOW_ORIGIN, ACCESS_CONTROL_REQUEST_HEADERS, ACCESS_CONTROL_REQUEST_METHOD,
    AUTHORIZATION, ORIGIN,
};
use serde::{Deserialize, Serialize};
use specta::Type;

const DEFAULT_TAURI_ORIGIN: &str = "tauri://localhost";
const CORS_SNIPPET: &str = "[daemon]\ncors_origins = [\"tauri://localhost\", \"http://tauri.localhost\", \"https://tauri.localhost\"]";

/// 远端服务端连通性测试与故障诊断结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct RemoteConnectionTestResult {
    /// 三段校验（网络探活 + 桌面端 CORS + 鉴权）全部通过时为 `true`。
    pub ok: bool,
    /// 结构化诊断码（`ok` / `invalid_url` / `tls_error` / `timeout` / `network_unreachable` / `not_melo_server` / `http_error` / `cors_blocked` / `auth_required` / `auth_invalid`）。
    pub code: String,
    /// 面向用户的简明结论（适合徽章或标题展示）。
    pub summary: String,
    /// 包含目标地址、HTTP 状态码或底层原因的详细说明。
    pub detail: String,
    /// 可执行的修复建议（通过时为 `None`）。
    pub suggestion: Option<String>,
    /// 当发生 CORS 拦截时附带可直接复制到服务端 `config.toml` 的配置片段。
    pub cors_config_snippet: Option<String>,
    /// 触发结论的 HTTP 状态码（网络层失败时为 `None`）。
    pub http_status: Option<u16>,
    /// 探测到的远端 Melo 服务端版本号。
    pub server_version: Option<String>,
    /// `/api/health` 直连往返耗时（毫秒）。
    pub latency_ms: Option<u32>,
    /// 服务端是否需要鉴权（已确认时返回 `Some(bool)`）。
    pub auth_required: Option<bool>,
    /// 桌面端 Origin 跨域放行是否正常。
    pub cors_ok: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct HealthEnvelope {
    data: Option<HealthPayload>,
}

#[derive(Debug, Deserialize)]
struct HealthPayload {
    status: Option<String>,
    version: Option<String>,
}

/// 规范化远端服务端地址并校验协议合法性。
///
/// # 参数
/// - `raw`：用户输入的服务端地址文本
///
/// # 返回值
/// - `Result<(String, reqwest::Url), Box<RemoteConnectionTestResult>>`：去除末尾 `/` 的地址与解析后的 URL
fn normalize_base_url(
    raw: &str,
) -> Result<(String, reqwest::Url), Box<RemoteConnectionTestResult>> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() || (!trimmed.starts_with("http://") && !trimmed.starts_with("https://")) {
        return Err(Box::new(RemoteConnectionTestResult {
            ok: false,
            code: "invalid_url".to_string(),
            summary: "服务端地址格式不正确".to_string(),
            detail: "服务端地址必须以 http:// 或 https:// 开头。".to_string(),
            suggestion: Some(
                "请填写完整地址，例如 http://192.168.1.10:38123 或 https://music.example.com。"
                    .to_string(),
            ),
            cors_config_snippet: None,
            http_status: None,
            server_version: None,
            latency_ms: None,
            auth_required: None,
            cors_ok: None,
        }));
    }
    let parsed = reqwest::Url::parse(trimmed).map_err(|err| {
        Box::new(RemoteConnectionTestResult {
            ok: false,
            code: "invalid_url".to_string(),
            summary: "服务端地址无法解析".to_string(),
            detail: format!("URL 解析失败：{err}"),
            suggestion: Some("请检查地址中是否包含多余空格、非法端口或拼写错误。".to_string()),
            cors_config_snippet: None,
            http_status: None,
            server_version: None,
            latency_ms: None,
            auth_required: None,
            cors_ok: None,
        })
    })?;
    if parsed.host_str().is_none() {
        return Err(Box::new(RemoteConnectionTestResult {
            ok: false,
            code: "invalid_url".to_string(),
            summary: "服务端地址缺少主机名".to_string(),
            detail: format!("地址 `{trimmed}` 缺少有效的主机名或 IP。"),
            suggestion: Some("请填写包含域名或 IP 的完整地址。".to_string()),
            cors_config_snippet: None,
            http_status: None,
            server_version: None,
            latency_ms: None,
            auth_required: None,
            cors_ok: None,
        }));
    }
    Ok((trimmed.to_string(), parsed))
}

/// 归类 `reqwest` 网络传输错误（区分 TLS 证书、超时与一般网络不可达）。
///
/// # 参数
/// - `err`：`reqwest::Error`
/// - `base_url`：目标服务端基础地址
///
/// # 返回值
/// - `RemoteConnectionTestResult`：结构化网络诊断结果
fn classify_transport_error(err: &reqwest::Error, base_url: &str) -> RemoteConnectionTestResult {
    let mut chain = err.to_string();
    let mut cursor = err.source();
    while let Some(source) = cursor {
        chain.push_str(" | ");
        chain.push_str(&source.to_string());
        cursor = source.source();
    }
    let lower = chain.to_ascii_lowercase();

    let is_tls = lower.contains("certificate")
        || lower.contains("tls")
        || lower.contains("ssl")
        || lower.contains("unknown issuer")
        || lower.contains("self-signed")
        || lower.contains("invalid peer")
        || lower.contains("handshake");

    if is_tls {
        return RemoteConnectionTestResult {
            ok: false,
            code: "tls_error".to_string(),
            summary: "HTTPS 证书校验失败".to_string(),
            detail: format!("连接 {base_url} 时 TLS 握手被拒绝：{chain}"),
            suggestion: Some(
                "服务端使用了自签名或内网私有 CA 证书。请将该根证书导入系统信任链，或在可信内网/Tailscale 环境下改用 http:// 地址。"
                    .to_string(),
            ),
            cors_config_snippet: None,
            http_status: None,
            server_version: None,
            latency_ms: None,
            auth_required: None,
            cors_ok: None,
        };
    }

    if err.is_timeout() {
        return RemoteConnectionTestResult {
            ok: false,
            code: "timeout".to_string(),
            summary: "连接远端服务端超时".to_string(),
            detail: format!("请求 {base_url}/api/health 在 6 秒内未收到响应。"),
            suggestion: Some(
                "请确认服务端已启动、目标端口已放行，且当前设备与服务端在同一局域网或 VPN / Tailscale 网络内。"
                    .to_string(),
            ),
            cors_config_snippet: None,
            http_status: None,
            server_version: None,
            latency_ms: None,
            auth_required: None,
            cors_ok: None,
        };
    }

    RemoteConnectionTestResult {
        ok: false,
        code: "network_unreachable".to_string(),
        summary: "无法连接到远端服务端".to_string(),
        detail: format!("请求 {base_url}/api/health 失败：{chain}"),
        suggestion: Some(
            "请检查域名/IP 与端口是否正确，确认服务端进程正在运行，且本机能够访问该内网/VPN 地址。"
                .to_string(),
        ),
        cors_config_snippet: None,
        http_status: None,
        server_version: None,
        latency_ms: None,
        auth_required: None,
        cors_ok: None,
    }
}

/// 判断响应中的 `Access-Control-Allow-Origin` 头是否放行指定桌面端 Origin。
fn response_allows_origin(resp: &reqwest::Response, expected_origin: &str) -> bool {
    resp.headers()
        .get(ACCESS_CONTROL_ALLOW_ORIGIN)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|val| val == expected_origin || val == "*")
}

/// 对目标远端 Melo 服务端执行三段式连接诊断：
/// 1. 直连 `/api/health` 校验网络可达性、TLS 证书与 Melo 服务身份；
/// 2. 携带桌面端 WebView `Origin` 校验 GET 与 OPTIONS 预检 CORS 放行情况；
/// 3. 携带（或不带）Bearer Token 校验 `/api/system/me` 鉴权状态。
///
/// # 参数
/// - `base_url`：远端服务端基础地址（如 `http://melo.internal`）
/// - `token`：用户填写的 Bearer Token（免登服务可为空）
/// - `webview_origin`：当前桌面端 WebView 的 `window.location.origin`（缺省回退 `tauri://localhost`）
///
/// # 返回值
/// - `RemoteConnectionTestResult`：完整结构化诊断结果（永不吞掉底层原因）
pub async fn probe_remote_server(
    base_url: &str,
    token: &str,
    webview_origin: Option<&str>,
) -> RemoteConnectionTestResult {
    let (base, parsed_url) = match normalize_base_url(base_url) {
        Ok(v) => v,
        Err(diag) => return *diag,
    };
    let token = token.trim();
    let effective_origin = webview_origin
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "null")
        .unwrap_or(DEFAULT_TAURI_ORIGIN);

    let client = match reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(4))
        .timeout(Duration::from_secs(6))
        .build()
    {
        Ok(c) => c,
        Err(err) => {
            return RemoteConnectionTestResult {
                ok: false,
                code: "network_unreachable".to_string(),
                summary: "初始化 HTTP 探测客户端失败".to_string(),
                detail: err.to_string(),
                suggestion: None,
                cors_config_snippet: None,
                http_status: None,
                server_version: None,
                latency_ms: None,
                auth_required: None,
                cors_ok: None,
            };
        }
    };

    // 1. 直连 /api/health（不带 Origin，先验证网络/TLS 与目标是否为 Melo 服务）
    let health_url = format!("{base}/api/health");
    let started = Instant::now();
    let health_resp = match client.get(&health_url).send().await {
        Ok(r) => r,
        Err(err) => return classify_transport_error(&err, &base),
    };
    let latency_ms = started.elapsed().as_millis().min(u32::MAX as u128) as u32;
    let health_status = health_resp.status();
    if !health_status.is_success() {
        return RemoteConnectionTestResult {
            ok: false,
            code: "http_error".to_string(),
            summary: format!("服务端返回异常状态（HTTP {}）", health_status.as_u16()),
            detail: format!("GET {health_url} 返回 HTTP {health_status}（耗时 {latency_ms}ms）。"),
            suggestion: Some(
                "请确认该地址指向正在运行的 Melo 服务端，且反向代理已正确转发 /api/ 路径。"
                    .to_string(),
            ),
            cors_config_snippet: None,
            http_status: Some(health_status.as_u16()),
            server_version: None,
            latency_ms: Some(latency_ms),
            auth_required: None,
            cors_ok: None,
        };
    }

    let health_parsed = health_resp.json::<HealthEnvelope>().await.ok();
    let server_version = health_parsed
        .as_ref()
        .and_then(|env| env.data.as_ref())
        .and_then(|d| d.version.clone())
        .filter(|v| !v.trim().is_empty());
    let has_status = health_parsed
        .as_ref()
        .and_then(|env| env.data.as_ref())
        .and_then(|d| d.status.as_ref())
        .is_some();

    if server_version.is_none() || !has_status {
        return RemoteConnectionTestResult {
            ok: false,
            code: "not_melo_server".to_string(),
            summary: "目标地址不是 Melo 服务端".to_string(),
            detail: format!(
                "GET {health_url} 返回了 HTTP 200，但响应体不是标准的 Melo 健康检查 JSON。"
            ),
            suggestion: Some(
                "请检查地址和端口是否指向了其他 Web 服务或反向代理默认页。".to_string(),
            ),
            cors_config_snippet: None,
            http_status: Some(health_status.as_u16()),
            server_version: None,
            latency_ms: Some(latency_ms),
            auth_required: None,
            cors_ok: None,
        };
    }
    let version_label = server_version
        .as_deref()
        .map(|v| format!("v{v}"))
        .unwrap_or_else(|| "未知版本".to_string());

    // 2. 携带桌面端 WebView Origin 探测 GET 与 OPTIONS 预检，检测 CORS / Origin Guard 拦截
    let target_origin = parsed_url.origin().ascii_serialization();
    let is_cross_origin = target_origin != effective_origin;
    if is_cross_origin {
        let cors_get = client
            .get(&health_url)
            .header(ORIGIN, effective_origin)
            .send()
            .await;
        let cors_options = client
            .request(reqwest::Method::OPTIONS, format!("{base}/api/system/me"))
            .header(ORIGIN, effective_origin)
            .header(ACCESS_CONTROL_REQUEST_METHOD, "GET")
            .header(ACCESS_CONTROL_REQUEST_HEADERS, "authorization")
            .send()
            .await;

        let (get_ok, get_status_code) = match &cors_get {
            Ok(resp) => (
                resp.status().is_success() && response_allows_origin(resp, effective_origin),
                Some(resp.status().as_u16()),
            ),
            Err(_) => (false, None),
        };
        let (opt_ok, opt_status_code) = match &cors_options {
            Ok(resp) => (
                resp.status().is_success() && response_allows_origin(resp, effective_origin),
                Some(resp.status().as_u16()),
            ),
            Err(_) => (false, None),
        };

        if !get_ok || !opt_ok {
            let reported_status = get_status_code
                .filter(|code| *code >= 400)
                .or_else(|| opt_status_code.filter(|code| *code >= 400))
                .or(get_status_code)
                .or(opt_status_code);
            let status_hint = reported_status
                .map(|c| format!("HTTP {c}"))
                .unwrap_or_else(|| "缺少 CORS 响应头".to_string());
            return RemoteConnectionTestResult {
                ok: false,
                code: "cors_blocked".to_string(),
                summary: format!("服务端拦截了桌面端跨域请求（{status_hint}）"),
                detail: format!(
                    "服务端已连通（{version_label}，{latency_ms}ms），但未放行桌面端来源 `{effective_origin}`（GET 状态：{:?}，OPTIONS 预检状态：{:?}）。",
                    get_status_code, opt_status_code
                ),
                suggestion: Some(
                    "请将远端 Melo 服务端升级至最新版本（已默认放行桌面端来源），或在服务端 config.toml 的 [daemon] 段添加下方 cors_origins 后重启服务。"
                        .to_string(),
                ),
                cors_config_snippet: Some(CORS_SNIPPET.to_string()),
                http_status: reported_status,
                server_version,
                latency_ms: Some(latency_ms),
                auth_required: None,
                cors_ok: Some(false),
            };
        }
    }

    // 3. 校验 /api/system/me 鉴权状态（区分免登、缺 Token 401 与错误 Token 401）
    let me_url = format!("{base}/api/system/me");
    let mut me_req = client.get(&me_url);
    if is_cross_origin {
        me_req = me_req.header(ORIGIN, effective_origin);
    }
    if !token.is_empty() {
        me_req = me_req.header(AUTHORIZATION, format!("Bearer {token}"));
    }
    let me_resp = match me_req.send().await {
        Ok(r) => r,
        Err(err) => return classify_transport_error(&err, &base),
    };
    let me_status = me_resp.status();

    if me_status.is_success() {
        let summary = if token.is_empty() {
            format!("连接正常（免登模式 · {version_label} · {latency_ms}ms）")
        } else {
            format!("连接正常 · 鉴权通过（{version_label} · {latency_ms}ms）")
        };
        return RemoteConnectionTestResult {
            ok: true,
            code: "ok".to_string(),
            summary,
            detail: format!(
                "已连通 {base}（{version_label}，耗时 {latency_ms}ms），桌面端跨域与接口鉴权均正常。"
            ),
            suggestion: None,
            cors_config_snippet: None,
            http_status: Some(me_status.as_u16()),
            server_version,
            latency_ms: Some(latency_ms),
            auth_required: Some(!token.is_empty()),
            cors_ok: Some(true),
        };
    }

    if me_status == reqwest::StatusCode::UNAUTHORIZED {
        if token.is_empty() {
            return RemoteConnectionTestResult {
                ok: false,
                code: "auth_required".to_string(),
                summary: "服务端已开启鉴权，请填写 Bearer Token".to_string(),
                detail: format!(
                    "服务端已连通（{version_label}，{latency_ms}ms）且跨域配置正常，但访问 /api/system/me 返回 HTTP 401。"
                ),
                suggestion: Some(
                    "请在「Bearer Token」输入框中填入服务端的 MELO_API_TOKEN（与 Web 端登录密钥相同）。"
                        .to_string(),
                ),
                cors_config_snippet: None,
                http_status: Some(401),
                server_version,
                latency_ms: Some(latency_ms),
                auth_required: Some(true),
                cors_ok: Some(true),
            };
        }
        return RemoteConnectionTestResult {
            ok: false,
            code: "auth_invalid".to_string(),
            summary: "Bearer Token 鉴权失败（HTTP 401）".to_string(),
            detail: format!(
                "服务端已连通（{version_label}，{latency_ms}ms）且跨域配置正常，但填入的密钥被服务端拒绝（HTTP 401）。"
            ),
            suggestion: Some(
                "请核对 MELO_API_TOKEN 是否完整、是否误粘贴多余字符，或服务端密钥已更换。"
                    .to_string(),
            ),
            cors_config_snippet: None,
            http_status: Some(401),
            server_version,
            latency_ms: Some(latency_ms),
            auth_required: Some(true),
            cors_ok: Some(true),
        };
    }

    if me_status == reqwest::StatusCode::FORBIDDEN {
        return RemoteConnectionTestResult {
            ok: false,
            code: "cors_blocked".to_string(),
            summary: "服务端拒绝了桌面端访问（HTTP 403）".to_string(),
            detail: format!(
                "服务端已连通（{version_label}，{latency_ms}ms），但携带来源 `{effective_origin}` 访问 /api/system/me 返回 HTTP 403。"
            ),
            suggestion: Some(
                "请检查服务端或反向代理是否限制了 Origin / CORS，或在服务端 config.toml 的 [daemon] 段添加下方 cors_origins 后重启。"
                    .to_string(),
            ),
            cors_config_snippet: Some(CORS_SNIPPET.to_string()),
            http_status: Some(403),
            server_version,
            latency_ms: Some(latency_ms),
            auth_required: None,
            cors_ok: Some(false),
        };
    }

    RemoteConnectionTestResult {
        ok: false,
        code: "http_error".to_string(),
        summary: format!("鉴权探测返回异常状态（HTTP {}）", me_status.as_u16()),
        detail: format!("GET {me_url} 返回 HTTP {me_status}（{version_label}，{latency_ms}ms）。"),
        suggestion: Some("请检查服务端日志与反向代理转发规则是否正常。".to_string()),
        cors_config_snippet: None,
        http_status: Some(me_status.as_u16()),
        server_version,
        latency_ms: Some(latency_ms),
        auth_required: None,
        cors_ok: Some(true),
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    use super::probe_remote_server;

    /// 启动轻量单线程 HTTP 桩服务，按请求行和请求头动态返回测试响应。
    fn spawn_mock_server<F>(max_requests: usize, handler: F) -> String
    where
        F: Fn(&str, &str, &str) -> String + Send + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock listener");
        let addr = listener.local_addr().expect("mock local_addr");
        thread::spawn(move || {
            for _ in 0..max_requests {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let mut lines = req.lines();
                let first = lines.next().unwrap_or("");
                let mut parts = first.split_whitespace();
                let method = parts.next().unwrap_or("");
                let path = parts.next().unwrap_or("");
                let response = handler(method, path, &req);
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        format!("http://{}", addr)
    }

    fn json_response(status: &str, body: &str, extra_headers: &str) -> String {
        format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{extra_headers}Connection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[test]
    fn rejects_invalid_url_without_network_call() {
        tauri::async_runtime::block_on(async {
            let res = probe_remote_server("melo.internal", "", None).await;
            assert!(!res.ok);
            assert_eq!(res.code, "invalid_url");
            assert!(res.suggestion.is_some());
        });
    }

    #[test]
    fn detects_cors_403_block_with_actionable_config_snippet() {
        tauri::async_runtime::block_on(async {
            let base = spawn_mock_server(4, |method, path, raw| {
                let has_origin = raw.to_ascii_lowercase().contains("origin:");
                if has_origin {
                    return "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .to_string();
                }
                if method == "GET" && path == "/api/health" {
                    return json_response(
                        "200 OK",
                        r#"{"data":{"status":"ok","version":"2.4.1"}}"#,
                        "",
                    );
                }
                "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    .to_string()
            });

            let res = probe_remote_server(&base, "secret-token", Some("tauri://localhost")).await;
            assert!(!res.ok);
            assert_eq!(res.code, "cors_blocked");
            assert_eq!(res.http_status, Some(403));
            assert_eq!(res.cors_ok, Some(false));
            assert_eq!(res.server_version.as_deref(), Some("2.4.1"));
            assert!(
                res.cors_config_snippet
                    .as_deref()
                    .is_some_and(|s| s.contains("tauri://localhost"))
            );
        });
    }

    #[test]
    fn distinguishes_missing_token_invalid_token_and_valid_token() {
        tauri::async_runtime::block_on(async {
            let handler = |method: &str, path: &str, raw: &str| {
                let cors = "Access-Control-Allow-Origin: tauri://localhost\r\n";
                if method == "OPTIONS" {
                    return format!(
                        "HTTP/1.1 200 OK\r\n{cors}Content-Length: 0\r\nConnection: close\r\n\r\n"
                    );
                }
                if path == "/api/health" {
                    return json_response(
                        "200 OK",
                        r#"{"data":{"status":"ok","version":"2.4.2"}}"#,
                        cors,
                    );
                }
                if path == "/api/system/me" {
                    if raw.contains("Bearer right-key") {
                        return json_response("200 OK", r#"{"data":{"role":"admin"}}"#, cors);
                    }
                    return json_response("401 Unauthorized", r#"{"error":"unauthorized"}"#, cors);
                }
                "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    .to_string()
            };

            let base1 = spawn_mock_server(4, handler);
            let missing = probe_remote_server(&base1, "", Some("tauri://localhost")).await;
            assert!(!missing.ok);
            assert_eq!(missing.code, "auth_required");
            assert_eq!(missing.http_status, Some(401));
            assert_eq!(missing.cors_ok, Some(true));

            let base2 = spawn_mock_server(4, handler);
            let wrong = probe_remote_server(&base2, "wrong-key", Some("tauri://localhost")).await;
            assert!(!wrong.ok);
            assert_eq!(wrong.code, "auth_invalid");
            assert_eq!(wrong.http_status, Some(401));

            let base3 = spawn_mock_server(4, handler);
            let ok = probe_remote_server(&base3, "right-key", Some("tauri://localhost")).await;
            assert!(ok.ok);
            assert_eq!(ok.code, "ok");
            assert_eq!(ok.server_version.as_deref(), Some("2.4.2"));
            assert_eq!(ok.cors_ok, Some(true));
        });
    }

    #[test]
    fn detects_non_melo_server_response() {
        tauri::async_runtime::block_on(async {
            let base = spawn_mock_server(2, |_m, _p, _r| {
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 13\r\nConnection: close\r\n\r\n<html></html>"
                    .to_string()
            });
            let res = probe_remote_server(&base, "", Some("tauri://localhost")).await;
            assert!(!res.ok);
            assert_eq!(res.code, "not_melo_server");
        });
    }
}
