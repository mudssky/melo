use assert_cmd::Command;
use predicates::prelude::*;
use tokio::net::TcpListener;

/// 注入活动 runtime task 后启动 test daemon。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `(String, String)`：base URL 与 task_id
async fn spawn_daemon_with_active_task() -> (String, String) {
    let state = melo::daemon::app::AppState::for_test().await;
    let handle = state.runtime_tasks().start_scan("D:/Music".to_string(), 2);
    let task_id = state.runtime_tasks().current().unwrap().task_id.clone();
    handle.mark_indexing(1, 1, Some("a.flac".to_string()));

    let app = melo::daemon::server::router(state);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://{addr}"), task_id)
}

/// show 在空闲时返回 task=null。
#[tokio::test(flavor = "multi_thread")]
async fn tasks_show_idle_returns_null_task() {
    let app = melo::daemon::app::test_router().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.env("MELO_BASE_URL", format!("http://{addr}"));
    cmd.args(["--format", "json", "tasks", "show"]);

    let assert = cmd.assert().success();
    let stdout = String::from_utf8_lossy(&assert.get_output().stdout);
    let value: serde_json::Value =
        serde_json::from_str(stdout.lines().next().expect("stdout")).expect("json");
    assert_eq!(value["ok"], true);
    assert!(value.get("task").is_some());
    assert!(value["task"].is_null());
}

/// show 在活动任务时返回 phase/task_id。
#[tokio::test(flavor = "multi_thread")]
async fn tasks_show_returns_active_task_snapshot() {
    let (base_url, task_id) = spawn_daemon_with_active_task().await;

    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.env("MELO_BASE_URL", &base_url);
    cmd.args(["--format", "json", "tasks", "show"]);

    let assert = cmd.assert().success();
    let stdout = String::from_utf8_lossy(&assert.get_output().stdout);
    let value: serde_json::Value =
        serde_json::from_str(stdout.lines().next().expect("stdout")).expect("json");
    assert_eq!(value["ok"], true);
    assert_eq!(value["task"]["task_id"], task_id);
    assert_eq!(value["task"]["phase"], "indexing");
}

/// wait 在空闲时立即 exit 0 且 reason=idle。
#[tokio::test(flavor = "multi_thread")]
async fn tasks_wait_idle_succeeds_immediately() {
    let app = melo::daemon::app::test_router().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.env("MELO_BASE_URL", format!("http://{addr}"));
    cmd.args([
        "--format",
        "json",
        "tasks",
        "wait",
        "--timeout-ms",
        "2000",
        "--interval-ms",
        "50",
    ]);

    let assert = cmd.assert().success();
    let stdout = String::from_utf8_lossy(&assert.get_output().stdout);
    let value: serde_json::Value =
        serde_json::from_str(stdout.lines().next().expect("stdout")).expect("json");
    assert_eq!(value["ok"], true);
    assert_eq!(value["reason"], "idle");
    assert!(value["task"].is_null());
}

/// wait 超时：活动任务未结束且 timeout 极短 → 非 0。
#[tokio::test(flavor = "multi_thread")]
async fn tasks_wait_timeout_exits_nonzero() {
    let (base_url, _) = spawn_daemon_with_active_task().await;

    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.env("MELO_BASE_URL", &base_url);
    cmd.args([
        "--format",
        "json",
        "tasks",
        "wait",
        "--timeout-ms",
        "80",
        "--interval-ms",
        "30",
    ]);

    let assert = cmd.assert().failure().code(1);
    let stderr = String::from_utf8_lossy(&assert.get_output().stderr);
    let envelope: serde_json::Value =
        serde_json::from_str(stderr.lines().next().expect("stderr")).expect("envelope");
    assert_eq!(envelope["ok"], false);
    assert!(
        envelope["message"]
            .as_str()
            .unwrap_or_default()
            .contains("timeout")
    );
}

/// wait 在任务 Completed 后 exit 0。
#[tokio::test(flavor = "multi_thread")]
async fn tasks_wait_completes_when_task_finishes() {
    let state = melo::daemon::app::AppState::for_test().await;
    let handle = state.runtime_tasks().start_scan("D:/Music".to_string(), 1);
    let task_id = state.runtime_tasks().current().unwrap().task_id.clone();

    let app = melo::daemon::server::router(state.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let base_url = format!("http://{addr}");

    // 短暂延迟后标记完成，模拟长任务结束。
    let handle2 = handle.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(80)).await;
        handle2.mark_completed(1);
    });

    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.env("MELO_BASE_URL", &base_url);
    cmd.args([
        "--format",
        "json",
        "tasks",
        "wait",
        "--timeout-ms",
        "3000",
        "--interval-ms",
        "40",
        "--task-id",
        &task_id,
    ]);

    let assert = cmd.assert().success();
    let stdout = String::from_utf8_lossy(&assert.get_output().stdout);
    let value: serde_json::Value =
        serde_json::from_str(stdout.lines().next().expect("stdout")).expect("json");
    assert_eq!(value["ok"], true);
    // 可能拿到 Completed 快照，或清槽后 task=null
    if !value["task"].is_null() {
        assert_eq!(value["task"]["task_id"], task_id);
        assert_eq!(value["task"]["phase"], "completed");
    }
}

/// root help 列出 tasks。
#[test]
fn root_help_lists_tasks() {
    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.env_remove("LC_ALL").env("LANG", "en_US.UTF-8");
    cmd.arg("--help");
    cmd.assert()
        .success()
        .stdout(predicate::str::contains("tasks"));
}
