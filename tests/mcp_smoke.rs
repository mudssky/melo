use assert_cmd::Command;
use std::io::Write;
use std::process::{Command as StdCommand, Stdio};
use std::time::Duration;
use tokio::net::TcpListener;

/// 向 melo-mcp stdio 写入 initialize + tools/list，断言 ≥5 tools。
#[test]
fn mcp_stdio_initialize_and_list_tools() {
    let melo_mcp = assert_cmd::cargo::cargo_bin("melo-mcp");
    let mut child = StdCommand::new(&melo_mcp)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn melo-mcp");

    {
        let stdin = child.stdin.as_mut().expect("stdin");
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"protocolVersion":"2024-11-05","capabilities":{{}},"clientInfo":{{"name":"test","version":"0"}}}}}}"#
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
    assert!(stdout.contains("\"name\":\"status\""), "stdout={stdout}");
    assert!(
        stdout.contains("\"name\":\"queue.select\""),
        "stdout={stdout}"
    );
    assert!(
        stdout.contains("starts_server_audio=false"),
        "expected silent semantics in descriptions"
    );
    let name_hits = stdout.matches("\"name\":\"").count();
    assert!(
        name_hits >= 5,
        "expected ≥5 tool names, got {name_hits}, stdout={stdout}"
    );
}

/// daemon 可用时 tools/call status 成功。
#[tokio::test(flavor = "multi_thread")]
async fn mcp_tools_call_status_against_daemon() {
    let app = melo::daemon::app::test_router().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let base_url = format!("http://{addr}");

    let melo_mcp = assert_cmd::cargo::cargo_bin("melo-mcp");
    let mut child = StdCommand::new(&melo_mcp)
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
            r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"protocolVersion":"2024-11-05","capabilities":{{}},"clientInfo":{{"name":"test","version":"0"}}}}}}"#
        )
        .unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","method":"notifications/initialized"}}"#
        )
        .unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{{"name":"status","arguments":{{}}}}}}"#
        )
        .unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{{"name":"bootstrap","arguments":{{}}}}}}"#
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
    assert!(
        stdout.contains("\"isError\":false") || stdout.contains("\\\"ok\\\":true"),
        "stdout={stdout}"
    );
    // 至少有一次成功 call 文本
    assert!(
        stdout.contains("playback_state") || stdout.contains("default_playback_mode"),
        "expected player/bootstrap fields, stdout={stdout}"
    );
}

/// 未知 tool → isError + usage 风格字段。
#[test]
fn mcp_tools_call_unknown_returns_error_envelope() {
    let melo_mcp = assert_cmd::cargo::cargo_bin("melo-mcp");
    let mut child = StdCommand::new(&melo_mcp)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn");

    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"protocolVersion":"2024-11-05","capabilities":{{}},"clientInfo":{{"name":"t","version":"0"}}}}}}"#
        )
        .unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{{"name":"not.a.tool","arguments":{{}}}}}}"#
        )
        .unwrap();
    }

    let output = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("\"isError\":true") || stdout.contains("isError\": true"));
    assert!(stdout.contains("unknown or non-exposed tool") || stdout.contains("usage"));
}

/// cargo bin 存在。
#[test]
fn melo_mcp_bin_runs_help_via_cargo() {
    // bin 无 --help clap；空 stdin 应立即退出 0
    let mut cmd = Command::cargo_bin("melo-mcp").unwrap();
    cmd.timeout(Duration::from_secs(5));
    // 关闭 stdin
    cmd.write_stdin("");
    cmd.assert().success();
}
