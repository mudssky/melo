use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

const MCP_ACCEPT: &str = "application/json, text/event-stream";

/// 从 Streamable HTTP 响应（`application/json` 或 `text/event-stream`）中提取首条 JSON-RPC 消息。
fn parse_mcp_jsonrpc_body(content_type: &str, raw: &[u8]) -> Value {
    let text = String::from_utf8_lossy(raw);
    if content_type.starts_with("application/json") {
        return serde_json::from_str(&text)
            .unwrap_or_else(|err| panic!("invalid JSON-RPC response: {err}; body={text}"));
    }
    // Streamable HTTP 默认返回 `text/event-stream`，按 SSE `data:` 行提取 JSON-RPC 帧。
    for line in text.lines() {
        if let Some(data) = line.strip_prefix("data:") {
            let trimmed = data.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
                return val;
            }
        }
    }
    panic!("no JSON-RPC payload found in SSE response (content-type={content_type}): {text}");
}

/// 构造一条 `POST /mcp` JSON-RPC 请求。
fn build_mcp_post(
    host: &str,
    bearer: Option<&str>,
    session_id: Option<&str>,
    payload: &Value,
) -> Request<Body> {
    let mut builder = Request::builder()
        .method(Method::POST)
        .uri("/mcp")
        .header(header::HOST, host)
        .header(header::ACCEPT, MCP_ACCEPT)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(token) = bearer {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    if let Some(sid) = session_id {
        builder = builder.header("mcp-session-id", sid);
    }
    builder.body(Body::from(payload.to_string())).unwrap()
}

/// 校验 `[mcp] http_enabled = false` 时 `/mcp` 直接返回 404（不回退 SPA `index.html`）。
#[tokio::test]
async fn http_mcp_disabled_returns_not_found() {
    let tmp = TempDir::new().unwrap();
    let mut settings = melo::core::config::settings::Settings::for_test(tmp.path().join("melo.db"));
    settings.mcp.http_enabled = false;
    let state = melo::daemon::app::AppState::for_test_with_settings(settings).await;
    let app = melo::daemon::server::router(state);

    let post_resp = app
        .clone()
        .oneshot(build_mcp_post(
            "127.0.0.1:38123",
            None,
            None,
            &json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {
                    "protocolVersion": "2025-03-26",
                    "capabilities": {},
                    "clientInfo": { "name": "test", "version": "0" }
                }
            }),
        ))
        .await
        .unwrap();
    assert_eq!(post_resp.status(), StatusCode::NOT_FOUND);

    let get_resp = app
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/mcp")
                .header(header::HOST, "127.0.0.1:38123")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(get_resp.status(), StatusCode::NOT_FOUND);
}

/// 校验启用 `[auth]` 时 `/mcp` 复用 Bearer Token 鉴权、支持反代域名 `Host`、列出 10 工具并遵守全局只读保护。
#[tokio::test]
async fn http_mcp_enforces_bearer_auth_and_shares_ten_tools_and_readonly_guard() {
    let tmp = TempDir::new().unwrap();
    let sample_mp3 = tmp.path().join("sample.mp3");
    std::fs::copy(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/full_test.mp3"),
        &sample_mp3,
    )
    .unwrap();

    let mut settings = melo::core::config::settings::Settings::for_test(tmp.path().join("melo.db"));
    settings.auth.enabled = true;
    settings.auth.token = "secret-http-mcp-token".to_string();
    settings.library.read_only = true;

    let state = melo::daemon::app::AppState::for_test_with_settings(settings).await;
    let song_id = state
        .library
        .ensure_song_id_for_path(&sample_mp3)
        .await
        .expect("scan temp mp3");
    let app = melo::daemon::server::router(state);

    let init_payload = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "mcphub-test", "version": "1.0.0" }
        }
    });

    // 1. 未带 Token 必须被 auth_middleware 返回 401
    let unauth = app
        .clone()
        .oneshot(build_mcp_post("melo.internal", None, None, &init_payload))
        .await
        .unwrap();
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

    // 2. 错误 Token 必须返回 401
    let wrong_token = app
        .clone()
        .oneshot(build_mcp_post(
            "melo.internal",
            Some("wrong-token"),
            None,
            &init_payload,
        ))
        .await
        .unwrap();
    assert_eq!(wrong_token.status(), StatusCode::UNAUTHORIZED);

    // 3. 合法 Bearer Token + 非 loopback 反代域名完成 initialize 握手
    let init_resp = app
        .clone()
        .oneshot(build_mcp_post(
            "melo.internal",
            Some("secret-http-mcp-token"),
            None,
            &init_payload,
        ))
        .await
        .unwrap();
    assert_eq!(init_resp.status(), StatusCode::OK);
    let session_id = init_resp
        .headers()
        .get("mcp-session-id")
        .expect("initialize must return Mcp-Session-Id header")
        .to_str()
        .unwrap()
        .to_string();
    let content_type = init_resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let init_bytes = axum::body::to_bytes(init_resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let init_json = parse_mcp_jsonrpc_body(&content_type, &init_bytes);
    assert_eq!(init_json["id"], 1);
    assert_eq!(init_json["result"]["serverInfo"]["name"], "melo-mcp");

    // 4. 发送 notifications/initialized
    let notif_resp = app
        .clone()
        .oneshot(build_mcp_post(
            "melo.internal",
            Some("secret-http-mcp-token"),
            Some(&session_id),
            &json!({
                "jsonrpc": "2.0",
                "method": "notifications/initialized"
            }),
        ))
        .await
        .unwrap();
    assert_eq!(notif_resp.status(), StatusCode::ACCEPTED);

    // 5. tools/list 校验精确返回 V2_MCP_TOOL_NAMES 的 10 个高内聚工具
    let list_resp = app
        .clone()
        .oneshot(build_mcp_post(
            "melo.internal",
            Some("secret-http-mcp-token"),
            Some(&session_id),
            &json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/list",
                "params": {}
            }),
        ))
        .await
        .unwrap();
    assert_eq!(list_resp.status(), StatusCode::OK);
    let list_ct = list_resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let list_bytes = axum::body::to_bytes(list_resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let list_json = parse_mcp_jsonrpc_body(&list_ct, &list_bytes);
    let tools = list_json["result"]["tools"]
        .as_array()
        .expect("tools/list array");
    assert_eq!(tools.len(), 10);
    let names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
    for expected in melo::mcp::V2_MCP_TOOL_NAMES {
        assert!(
            names.contains(expected),
            "missing expected tool `{expected}` in {names:?}"
        );
    }

    // 6. tools/call: melo_status（进程内直调，零网络环回）
    let status_resp = app
        .clone()
        .oneshot(build_mcp_post(
            "melo.internal",
            Some("secret-http-mcp-token"),
            Some(&session_id),
            &json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "melo_status",
                    "arguments": {}
                }
            }),
        ))
        .await
        .unwrap();
    assert_eq!(status_resp.status(), StatusCode::OK);
    let status_ct = status_resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let status_bytes = axum::body::to_bytes(status_resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let status_json = parse_mcp_jsonrpc_body(&status_ct, &status_bytes);
    assert_ne!(status_json["result"]["isError"], true, "{status_json}");
    let status_data: Value = serde_json::from_str(
        status_json["result"]["content"][0]["text"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert!(status_data.get("player").is_some());
    assert!(status_data.get("daemon").is_some());

    // 7. tools/call: melo_library_search（action=stats）
    let lib_resp = app
        .clone()
        .oneshot(build_mcp_post(
            "melo.internal",
            Some("secret-http-mcp-token"),
            Some(&session_id),
            &json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "melo_library_search",
                    "arguments": { "action": "stats" }
                }
            }),
        ))
        .await
        .unwrap();
    assert_eq!(lib_resp.status(), StatusCode::OK);
    let lib_ct = lib_resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let lib_bytes = axum::body::to_bytes(lib_resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let lib_json = parse_mcp_jsonrpc_body(&lib_ct, &lib_bytes);
    assert_ne!(lib_json["result"]["isError"], true, "{lib_json}");
    let lib_data: Value =
        serde_json::from_str(lib_json["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(lib_data["songs"], 1);

    // 8. tools/call: melo_track_update_tags 在 library.read_only=true 下必须被 Core 拦截
    let update_resp = app
        .clone()
        .oneshot(build_mcp_post(
            "melo.internal",
            Some("secret-http-mcp-token"),
            Some(&session_id),
            &json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "tools/call",
                "params": {
                    "name": "melo_track_update_tags",
                    "arguments": {
                        "song_id": song_id,
                        "title": "Should Be Blocked"
                    }
                }
            }),
        ))
        .await
        .unwrap();
    assert_eq!(update_resp.status(), StatusCode::OK);
    let update_ct = update_resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let update_bytes = axum::body::to_bytes(update_resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let update_json = parse_mcp_jsonrpc_body(&update_ct, &update_bytes);
    assert_eq!(
        update_json["result"]["isError"], true,
        "read_only library must reject tag writeback: {update_json}"
    );
    let err_text = update_json["result"]["content"][0]["text"]
        .as_str()
        .unwrap();
    assert!(
        err_text.contains("read_only") || err_text.contains("只读"),
        "expected read_only error detail, got: {err_text}"
    );

    // 9. DELETE /mcp 清理会话
    let delete_resp = app
        .oneshot(
            Request::builder()
                .method(Method::DELETE)
                .uri("/mcp")
                .header(header::HOST, "melo.internal")
                .header(header::AUTHORIZATION, "Bearer secret-http-mcp-token")
                .header("mcp-session-id", &session_id)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert!(
        matches!(delete_resp.status(), StatusCode::OK | StatusCode::ACCEPTED),
        "unexpected DELETE /mcp status: {}",
        delete_resp.status()
    );
}

/// 校验本机免登模式（`auth.enabled = false`）下 loopback 允许免密访问 `/mcp`，非 loopback Host 被 `origin_guard` 拦截。
#[tokio::test]
async fn http_mcp_loopback_no_auth_and_dns_rebinding_guard() {
    let app = melo::daemon::app::test_router().await;
    let init_payload = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "local-test", "version": "0" }
        }
    });

    // 本机 loopback 免登可正常初始化
    let ok_resp = app
        .clone()
        .oneshot(build_mcp_post("127.0.0.1:38123", None, None, &init_payload))
        .await
        .unwrap();
    assert_eq!(ok_resp.status(), StatusCode::OK);

    // 非 loopback Host 在免登态下被 origin_guard 拒绝（防 DNS 重绑定）
    let blocked = app
        .oneshot(build_mcp_post("evil.example", None, None, &init_payload))
        .await
        .unwrap();
    assert_eq!(blocked.status(), StatusCode::FORBIDDEN);
}
