use assert_cmd::Command;
use predicates::prelude::*;
use tokio::net::TcpListener;

/// 启动可扫描的临时库 daemon。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `(String, melo::test_support::TestHarness)`：base URL 与 harness
async fn spawn_content_daemon() -> (String, melo::test_support::TestHarness) {
    let harness = melo::test_support::TestHarness::new().await;
    let music_dir = harness.root.path().join("music");
    std::fs::create_dir_all(&music_dir).unwrap();
    std::fs::write(music_dir.join("blue-bird.mp3"), b"fake-audio").unwrap();
    std::fs::write(music_dir.join("blue-bird.lrc"), "[00:01.00]sidecar words").unwrap();

    let app = melo::daemon::app::test_router_with_settings(harness.settings.clone()).await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    (format!("http://{addr}"), harness)
}

/// `melo bootstrap` 输出含 runtime / default_playback_mode 的可解析 JSON。
#[tokio::test(flavor = "multi_thread")]
async fn bootstrap_command_prints_runtime_snapshot_json() {
    let app = melo::daemon::app::test_router().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.env("MELO_BASE_URL", format!("http://{addr}"));
    cmd.args(["--format", "json", "bootstrap"]);

    let assert = cmd.assert().success();
    let stdout = String::from_utf8_lossy(&assert.get_output().stdout);
    let value: serde_json::Value =
        serde_json::from_str(stdout.lines().next().expect("stdout json")).expect("bootstrap json");
    assert!(value.get("runtime").is_some());
    assert!(value.get("default_playback_mode").is_some());
    assert!(value["runtime"].get("playback_state").is_some());
    assert!(value["runtime"].get("volume_percent").is_some());
}

/// `melo track content --song-id` 返回曲目内容 JSON。
#[tokio::test(flavor = "multi_thread")]
async fn track_content_command_returns_song_content_json() {
    let (base_url, harness) = spawn_content_daemon().await;
    let music_dir = harness.root.path().join("music");
    let music_dir_text = music_dir.to_string_lossy().to_string();

    let mut scan = Command::cargo_bin("melo").unwrap();
    scan.env("MELO_BASE_URL", &base_url);
    scan.args(["library", "scan", &music_dir_text]);
    scan.assert().success();

    let list_output = {
        let mut list = Command::cargo_bin("melo").unwrap();
        list.env("MELO_BASE_URL", &base_url);
        list.args(["--format", "json", "library", "list"]);
        String::from_utf8(list.output().unwrap().stdout).unwrap()
    };
    let list_json: serde_json::Value =
        serde_json::from_str(list_output.lines().next().unwrap()).unwrap();
    let song_id = list_json["items"][0]["id"].as_i64().expect("song id");

    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.env("MELO_BASE_URL", &base_url);
    cmd.args([
        "--format",
        "json",
        "track",
        "content",
        "--song-id",
        &song_id.to_string(),
    ]);

    let assert = cmd.assert().success();
    let stdout = String::from_utf8_lossy(&assert.get_output().stdout);
    let value: serde_json::Value =
        serde_json::from_str(stdout.lines().next().expect("stdout json")).expect("content json");
    assert_eq!(value["song_id"], song_id);
    assert!(value.get("title").is_some());
    assert!(value.get("lyrics").is_some());
    assert!(value.get("refresh_token").is_some());
}

/// 不存在的 song_id 走业务失败 exit 1（A0 envelope）。
#[tokio::test(flavor = "multi_thread")]
async fn track_content_missing_song_exits_with_api_error_envelope() {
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
        "track",
        "content",
        "--song-id",
        "999999",
    ]);

    let assert = cmd.assert().failure().code(1);
    let stderr = String::from_utf8_lossy(&assert.get_output().stderr);
    let envelope: serde_json::Value =
        serde_json::from_str(stderr.lines().next().expect("stderr json")).expect("error envelope");
    assert_eq!(envelope["ok"], false);
    // 可能是 api_error 或 internal（视 Message 映射），但必须非 0 exit 且可解析
    assert!(envelope.get("code").is_some());
    assert!(
        envelope["message"]
            .as_str()
            .unwrap_or_default()
            .contains("999999")
            || envelope["message"]
                .as_str()
                .unwrap_or_default()
                .to_ascii_lowercase()
                .contains("song")
            || envelope["code"] == "api_error"
            || envelope["code"] == "internal"
    );
}

/// daemon 不可用时 bootstrap exit 3。
#[test]
fn bootstrap_daemon_unavailable_exits_3() {
    let temp = tempfile::tempdir().unwrap();
    let state_file = temp.path().join("missing-daemon.json");

    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.env("MELO_DAEMON_STATE_FILE", &state_file);
    cmd.args(["--format", "json", "bootstrap"]);

    let assert = cmd.assert().failure().code(3);
    let stderr = String::from_utf8_lossy(&assert.get_output().stderr);
    let envelope: serde_json::Value =
        serde_json::from_str(stderr.lines().next().expect("stderr json")).expect("error envelope");
    assert_eq!(envelope["code"], "daemon_unavailable");
}

/// root help 列出 bootstrap / track。
#[test]
fn root_help_lists_bootstrap_and_track() {
    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.env_remove("LC_ALL").env("LANG", "en_US.UTF-8");
    cmd.arg("--help");
    cmd.assert()
        .success()
        .stdout(predicate::str::contains("bootstrap"))
        .stdout(predicate::str::contains("track"));
}
