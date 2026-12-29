use assert_cmd::Command;
use predicates::prelude::*;
use std::time::Duration;
use tokio::net::TcpListener;

/// 非法 kind → exit 2 + usage envelope。
#[test]
fn watch_rejects_unknown_event_kind_with_usage_exit() {
    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.args(["--format", "json", "watch", "--events", "tui"]);
    let assert = cmd.assert().failure().code(2);
    let stderr = String::from_utf8_lossy(&assert.get_output().stderr);
    let envelope: serde_json::Value =
        serde_json::from_str(stderr.lines().next().expect("stderr")).expect("envelope");
    assert_eq!(envelope["ok"], false);
    assert_eq!(envelope["code"], "usage");
    assert!(
        envelope["message"]
            .as_str()
            .unwrap_or_default()
            .contains("unsupported_watch_event_kind")
    );
}

/// daemon 不可用 → exit 3。
#[test]
fn watch_daemon_unavailable_exits_3() {
    let temp = tempfile::tempdir().unwrap();
    let state_file = temp.path().join("missing-daemon.json");

    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.env("MELO_DAEMON_STATE_FILE", &state_file);
    cmd.env_remove("MELO_BASE_URL");
    cmd.args(["--format", "json", "watch", "--events", "library"]);
    let assert = cmd.assert().failure().code(3);
    let stderr = String::from_utf8_lossy(&assert.get_output().stderr);
    let envelope: serde_json::Value =
        serde_json::from_str(stderr.lines().next().expect("stderr")).expect("envelope");
    assert_eq!(envelope["code"], "daemon_unavailable");
}

/// root help 列出 watch。
#[test]
fn root_help_lists_watch() {
    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.env_remove("LC_ALL").env("LANG", "en_US.UTF-8");
    cmd.arg("--help");
    cmd.assert()
        .success()
        .stdout(predicate::str::contains("watch"));
}

/// 集成：订阅 library WS，发布 ScanCompleted，断言 NDJSON 行。
#[tokio::test(flavor = "multi_thread")]
async fn watch_prints_library_scan_completed_ndjson() {
    let state = melo::daemon::app::AppState::for_test().await;
    let app = melo::daemon::server::router(state.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let base_url = format!("http://{addr}");

    // 在 CLI 订阅就绪前后重复广播，避免握手竞态丢事件。
    let bus = state.events.clone();
    tokio::spawn(async move {
        for _ in 0..30 {
            bus.publish_library(melo::domain::events::LibraryEvent::ScanCompleted {
                queued_count: 3,
                source_label: "D:/Music".to_string(),
            });
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    });

    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.env("MELO_BASE_URL", &base_url);
    cmd.args(["watch", "--events", "library", "--max-events", "1"]);
    let assert = cmd.timeout(Duration::from_secs(8)).assert().success();
    let stdout = String::from_utf8_lossy(&assert.get_output().stdout);
    let line = stdout.lines().next().unwrap_or_else(|| {
        panic!(
            "expected ndjson line, stderr={:?}",
            String::from_utf8_lossy(&assert.get_output().stderr)
        )
    });
    let value: serde_json::Value = serde_json::from_str(line).expect("ndjson");
    assert_eq!(value["ok"], true);
    assert_eq!(value["stream"], "library");
    assert_eq!(value["event"]["type"], "scan_completed");
    assert_eq!(value["event"]["queued_count"], 3);
}

/// player 流会推初始 snapshot，max-events=1 应立即有行。
#[tokio::test(flavor = "multi_thread")]
async fn watch_player_emits_initial_snapshot_line() {
    let app = melo::daemon::app::test_router().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let base_url = format!("http://{addr}");

    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.env("MELO_BASE_URL", &base_url);
    cmd.args(["watch", "--events", "player", "--max-events", "1"]);
    let assert = cmd.timeout(Duration::from_secs(5)).assert().success();
    let stdout = String::from_utf8_lossy(&assert.get_output().stdout);
    let line = stdout.lines().next().expect("player line");
    let value: serde_json::Value = serde_json::from_str(line).expect("ndjson");
    assert_eq!(value["ok"], true);
    assert_eq!(value["stream"], "player");
    assert!(value["event"].get("playback_state").is_some() || value["event"].is_object());
}
