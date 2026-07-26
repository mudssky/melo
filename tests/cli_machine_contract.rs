use assert_cmd::Command;
use predicates::prelude::*;
use tokio::net::TcpListener;

/// `--format json` 下 status 输出为可 jq 的 compact JSON。
#[tokio::test(flavor = "multi_thread")]
async fn status_format_json_emits_compact_machine_json() {
    let app = melo::daemon::app::test_router().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.env("MELO_BASE_URL", format!("http://{addr}"));
    cmd.args(["--format", "json", "status"]);

    let assert = cmd.assert().success();
    let stdout = String::from_utf8_lossy(&assert.get_output().stdout);
    let line = stdout.lines().next().expect("stdout line");
    let value: serde_json::Value = serde_json::from_str(line).expect("compact json");
    assert!(value.get("snapshot").is_some());
    assert!(value.get("docs").is_some());
    // compact：单行，不应是 pretty 多行缩进块
    assert!(!line.contains("\n"));
}

/// daemon 不可用时 exit=3，envelope.code=daemon_unavailable。
#[test]
fn status_daemon_unavailable_exits_3_with_envelope() {
    let temp = tempfile::tempdir().unwrap();
    let state_file = temp.path().join("missing-daemon.json");

    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.env("MELO_DAEMON_STATE_FILE", &state_file);
    cmd.args(["--format", "json", "status"]);

    let assert = cmd.assert().failure().code(3);
    let stderr = String::from_utf8_lossy(&assert.get_output().stderr);
    let envelope: serde_json::Value =
        serde_json::from_str(stderr.lines().next().expect("stderr json")).expect("error envelope");
    assert_eq!(envelope["ok"], false);
    assert_eq!(envelope["code"], "daemon_unavailable");
    assert_eq!(envelope["api_code"], 0);
    assert!(
        envelope["message"]
            .as_str()
            .unwrap_or_default()
            .contains("daemon")
    );
    assert!(
        envelope["hint"]
            .as_str()
            .unwrap_or_default()
            .contains("melo daemon start")
    );
}

/// api_error 路径保留数字 api_code。
#[tokio::test(flavor = "multi_thread")]
async fn open_api_error_preserves_numeric_api_code_in_envelope() {
    let app = melo::daemon::app::test_router().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.env("MELO_BASE_URL", format!("http://{addr}"));
    cmd.args(["--format", "json", "cover.jpg"]);

    let assert = cmd.assert().failure().code(1);
    let stderr = String::from_utf8_lossy(&assert.get_output().stderr);
    let envelope: serde_json::Value =
        serde_json::from_str(stderr.lines().next().expect("stderr json")).expect("error envelope");
    assert_eq!(envelope["ok"], false);
    assert_eq!(envelope["code"], "api_error");
    assert!(envelope["api_code"].as_i64().unwrap_or_default() != 0);
    assert!(
        envelope["message"]
            .as_str()
            .unwrap_or_default()
            .contains("unsupported_open_format")
    );
}

/// queue show 在 --format json 下可解析。
#[tokio::test(flavor = "multi_thread")]
async fn queue_show_format_json_is_jq_parseable() {
    let app = melo::daemon::app::test_router().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.env("MELO_BASE_URL", format!("http://{addr}"));
    cmd.args(["queue", "show", "--format", "json"]);

    let assert = cmd.assert().success();
    let stdout = String::from_utf8_lossy(&assert.get_output().stdout);
    let value: serde_json::Value =
        serde_json::from_str(stdout.lines().next().expect("stdout")).expect("json");
    assert!(value.get("items").is_some() || value.get("queue").is_some() || value.is_object());
}
