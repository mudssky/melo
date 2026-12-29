use std::io::Write;
use std::process::{Command as StdCommand, Stdio};

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use tempfile::TempDir;
use tokio::net::TcpListener;
use tower::ServiceExt;

/// 向基于官方 `rmcp` 的 `melo-mcp` stdio 写入 initialize + tools/list，断言精确返回 10 个高内聚工具。
#[test]
fn rmcp_stdio_initialize_and_list_ten_cohesive_tools() {
    let melo_mcp = assert_cmd::cargo::cargo_bin!("melo-mcp");
    let mut child = StdCommand::new(melo_mcp)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn melo-mcp");

    {
        let stdin = child.stdin.as_mut().expect("stdin");
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"protocolVersion":"2025-03-26","capabilities":{{}},"clientInfo":{{"name":"test","version":"0"}}}}}}"#
        )
        .unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","method":"notifications/initialized"}}"#
        )
        .unwrap();
        writeln!(stdin, r#"{{"jsonrpc":"2.0","id":2,"method":"tools/list"}}"#).unwrap();
    }

    let output = child.wait_with_output().expect("wait");
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut list_tools_count = 0usize;
    for line in stdout.lines() {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(line)
            && val.get("id") == Some(&serde_json::json!(2))
        {
            let tools = val["result"]["tools"].as_array().expect("tools/list array");
            list_tools_count = tools.len();
            let names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
            for expected in melo::mcp::V2_MCP_TOOL_NAMES {
                assert!(
                    names.contains(expected),
                    "missing tool `{expected}` in {names:?}"
                );
            }
        }
    }
    assert_eq!(list_tools_count, 10, "stdout={stdout}");
}

/// daemon 可用时，通过 `rmcp` `tools/call` 调用 `melo_status`、`melo_audio_output`、`melo_plugin_discover`。
#[tokio::test(flavor = "multi_thread")]
async fn rmcp_tools_call_v2_endpoints_against_daemon() {
    let app = melo::daemon::app::test_router().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let base_url = format!("http://{addr}");

    let melo_mcp = assert_cmd::cargo::cargo_bin!("melo-mcp");
    let mut child = StdCommand::new(melo_mcp)
        .env("MELO_BASE_URL", &base_url)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn melo-mcp");

    {
        let stdin = child.stdin.as_mut().expect("stdin");
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"protocolVersion":"2025-03-26","capabilities":{{}},"clientInfo":{{"name":"test","version":"0"}}}}}}"#
        )
        .unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","method":"notifications/initialized"}}"#
        )
        .unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{{"name":"melo_status","arguments":{{}}}}}}"#
        )
        .unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{{"name":"melo_audio_output","arguments":{{"action":"status"}}}}}}"#
        )
        .unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{{"name":"melo_plugin_discover","arguments":{{"action":"list"}}}}}}"#
        )
        .unwrap();
    }

    let output = child.wait_with_output().expect("wait");
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("\"id\":3"), "stdout={stdout}");
    assert!(stdout.contains("\"id\":4"), "stdout={stdout}");
    assert!(stdout.contains("\"id\":5"), "stdout={stdout}");
    assert!(!stdout.contains("\"isError\":true"), "stdout={stdout}");
}

/// 校验 v2 新增 HTTP 端点（音频状态/电平、插件发现、内嵌标签写回与全局只读拦截 + 单 Bearer Token 鉴权边界）。
#[tokio::test]
async fn v2_audio_plugin_tags_and_auth_endpoints_work() {
    let tmp = TempDir::new().unwrap();
    let sample_mp3 = tmp.path().join("sample.mp3");
    std::fs::copy(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/full_test.mp3"),
        &sample_mp3,
    )
    .unwrap();

    let mut settings = melo::core::config::settings::Settings::for_test(tmp.path().join("melo.db"));
    settings.auth.enabled = true;
    settings.auth.token = "secret-v2-token".to_string();
    settings.plugins.enabled = true;
    settings.plugins.dirs = vec![
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("examples/plugins")
            .to_string_lossy()
            .into_owned(),
    ];

    let state = melo::daemon::app::AppState::for_test_with_settings(settings.clone()).await;
    let song_id = state
        .library
        .ensure_song_id_for_path(&sample_mp3)
        .await
        .expect("scan temp mp3");
    let app = melo::daemon::server::router(state);

    // 1. 未带 Bearer Token 访问受保护 v2 路由必须返回 401
    let unauth = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/plugins")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

    // 2. 携带 Bearer Token 查询已加载示例插件
    let plugins_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/plugins")
                .header(header::AUTHORIZATION, "Bearer secret-v2-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(plugins_resp.status(), StatusCode::OK);
    let body = axum::body::to_bytes(plugins_resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["data"]["plugins"][0]["id"], "demo-provider");

    // 3. 查询音频状态与非阻塞电平快照
    let audio_status = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/audio/status")
                .header(header::AUTHORIZATION, "Bearer secret-v2-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(audio_status.status(), StatusCode::OK);

    let meter_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/audio/meter")
                .header(header::AUTHORIZATION, "Bearer secret-v2-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(meter_resp.status(), StatusCode::OK);

    // 4. PATCH /api/library/songs/{id}/tags 原子写回内嵌标签 + LRC 歌词
    let patch_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PATCH)
                .uri(format!("/api/library/songs/{song_id}/tags"))
                .header(header::AUTHORIZATION, "Bearer secret-v2-token")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "title": "Updated v2 Title",
                        "artist": "Melo Artist",
                        "lyrics": "[00:00.00]Updated line"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(patch_resp.status(), StatusCode::OK);
    let patch_body = axum::body::to_bytes(patch_resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let patch_json: serde_json::Value = serde_json::from_slice(&patch_body).unwrap();
    assert_eq!(patch_json["data"]["title"], "Updated v2 Title");
    assert_eq!(patch_json["data"]["has_lyrics"], true);
}
