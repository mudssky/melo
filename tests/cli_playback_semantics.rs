use assert_cmd::Command;
use predicates::prelude::*;
use tokio::net::TcpListener;

/// 向 test daemon 填入两条队列项并返回监听地址。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `String`：形如 `http://127.0.0.1:port` 的 base URL
async fn spawn_daemon_with_two_queue_items() -> String {
    let state = melo::daemon::app::AppState::for_test().await;
    state
        .player
        .append(melo::core::model::player::QueueItem {
            song_id: 1,
            path: "tests/fixtures/full_test.mp3".into(),
            title: "Track One".into(),
            duration_seconds: Some(100.0),
        })
        .await
        .unwrap();
    state
        .player
        .append(melo::core::model::player::QueueItem {
            song_id: 2,
            path: "tests/fixtures/full_test.mp3".into(),
            title: "Track Two".into(),
            duration_seconds: Some(120.0),
        })
        .await
        .unwrap();
    // 先定位到 0，再由 CLI select/skip 推进。
    state.player.select_index(0).await.unwrap();

    let app = melo::daemon::server::router(state);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

/// `queue select` 更新 current，JSON 含新 queue_index，且不走 play 出声路径。
#[tokio::test(flavor = "multi_thread")]
async fn queue_select_updates_current_index_without_requiring_server_audio() {
    let base_url = spawn_daemon_with_two_queue_items().await;

    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.env("MELO_BASE_URL", &base_url);
    cmd.args(["--format", "json", "queue", "select", "1"]);

    let assert = cmd.assert().success();
    let stdout = String::from_utf8_lossy(&assert.get_output().stdout);
    let value: serde_json::Value =
        serde_json::from_str(stdout.lines().next().expect("stdout json")).expect("snapshot");
    assert_eq!(value["queue_index"], 1);
    assert_eq!(value["queue_len"], 2);
    // select 语义：定位后应为 Paused，而不是 Playing（不启动服务器出声）
    assert_eq!(value["playback_state"], "paused");
}

/// `player skip-next` 推进索引且保持不出声。
#[tokio::test(flavor = "multi_thread")]
async fn player_skip_next_advances_index_without_server_audio() {
    let base_url = spawn_daemon_with_two_queue_items().await;

    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.env("MELO_BASE_URL", &base_url);
    cmd.args(["--format", "json", "player", "skip-next"]);

    let assert = cmd.assert().success();
    let stdout = String::from_utf8_lossy(&assert.get_output().stdout);
    let value: serde_json::Value =
        serde_json::from_str(stdout.lines().next().expect("stdout json")).expect("snapshot");
    assert_eq!(value["queue_index"], 1);
    assert_eq!(value["playback_state"], "paused");
}

/// `player skip-prev` 回退索引。
#[tokio::test(flavor = "multi_thread")]
async fn player_skip_prev_moves_to_previous_index() {
    let base_url = spawn_daemon_with_two_queue_items().await;

    // 先跳到末项
    let mut next = Command::cargo_bin("melo").unwrap();
    next.env("MELO_BASE_URL", &base_url);
    next.args(["--format", "json", "player", "skip-next"]);
    next.assert().success();

    let mut prev = Command::cargo_bin("melo").unwrap();
    prev.env("MELO_BASE_URL", &base_url);
    prev.args(["--format", "json", "player", "skip-prev"]);

    let assert = prev.assert().success();
    let stdout = String::from_utf8_lossy(&assert.get_output().stdout);
    let value: serde_json::Value =
        serde_json::from_str(stdout.lines().next().expect("stdout json")).expect("snapshot");
    assert_eq!(value["queue_index"], 0);
    assert_eq!(value["playback_state"], "paused");
}

/// help 暴露新子命令文案。
#[test]
fn queue_and_player_help_list_select_and_skip() {
    let mut queue_help = Command::cargo_bin("melo").unwrap();
    queue_help
        .env_remove("LC_ALL")
        .env("LANG", "en_US.UTF-8")
        .args(["queue", "--help"]);
    queue_help
        .assert()
        .success()
        .stdout(predicate::str::contains("select"))
        .stdout(predicate::str::contains("without starting server audio"));

    let mut player_help = Command::cargo_bin("melo").unwrap();
    player_help
        .env_remove("LC_ALL")
        .env("LANG", "en_US.UTF-8")
        .args(["player", "--help"]);
    player_help
        .assert()
        .success()
        .stdout(predicate::str::contains("skip-next"))
        .stdout(predicate::str::contains("skip-prev"));
}

/// tools catalog 三字段仍为 starts_server_audio=false。
#[test]
fn tools_catalog_marks_select_and_skip_without_server_audio() {
    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.args(["--format", "json", "tools"]);
    let assert = cmd.assert().success();
    let stdout = String::from_utf8_lossy(&assert.get_output().stdout);
    let value: serde_json::Value =
        serde_json::from_str(stdout.lines().next().expect("stdout json")).expect("catalog");
    let tools = value["tools"].as_array().expect("tools");

    for name in ["queue.select", "player.skip_next", "player.skip_prev"] {
        let tool = tools
            .iter()
            .find(|item| item["name"] == name)
            .unwrap_or_else(|| panic!("missing {name}"));
        assert_eq!(tool["starts_server_audio"], false, "{name}");
        assert_eq!(tool["mutates_queue"], false, "{name}");
    }
}
