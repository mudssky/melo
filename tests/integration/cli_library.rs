use assert_cmd::Command;
use predicates::prelude::*;
use std::path::PathBuf;
use tokio::net::TcpListener;

/// 启动带临时库的测试 daemon，并返回可访问基地址。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `(String, melo::test_support::TestHarness)`：基地址与 harness
async fn spawn_library_daemon() -> (String, melo::test_support::TestHarness) {
    let harness = melo::test_support::TestHarness::new().await;
    let music_dir = harness.root.path().join("music");
    std::fs::create_dir_all(&music_dir).unwrap();
    std::fs::write(music_dir.join("blue-bird.mp3"), b"fake-audio").unwrap();
    std::fs::write(music_dir.join("blue-bird.lrc"), "[00:01.00]sidecar words").unwrap();
    std::fs::write(music_dir.join("cover.jpg"), b"jpeg").unwrap();

    let mut settings = harness.settings.clone();
    settings.auth.enabled = true;
    settings.auth.token = "cli+test&auth".into();
    let app = melo::daemon::app::test_router_with_settings(settings).await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    (format!("http://{addr}"), harness)
}

#[tokio::test(flavor = "multi_thread")]
async fn cli_library_scan_list_search_show_stats() {
    let (base_url, harness) = spawn_library_daemon().await;
    let music_dir = harness.root.path().join("music");
    let music_dir_text = music_dir.to_string_lossy().to_string();

    let mut scan = Command::cargo_bin("melo").unwrap();
    scan.env("MELO_BASE_URL", &base_url)
        .env("MELO_API_TOKEN", "cli+test&auth");
    scan.args(["library", "scan", &music_dir_text]);
    scan.assert()
        .success()
        .stdout(predicate::str::contains("song_count"));

    let mut list = Command::cargo_bin("melo").unwrap();
    list.env("MELO_BASE_URL", &base_url)
        .env("MELO_API_TOKEN", "cli+test&auth");
    list.args(["library", "list", "--limit", "10"]);
    list.assert()
        .success()
        .stdout(predicate::str::contains("blue-bird"))
        .stdout(predicate::str::contains("\"total\""));

    let mut search = Command::cargo_bin("melo").unwrap();
    search
        .env("MELO_BASE_URL", &base_url)
        .env("MELO_API_TOKEN", "cli+test&auth");
    search.args(["library", "search", "blue"]);
    search
        .assert()
        .success()
        .stdout(predicate::str::contains("blue-bird"));

    // show 需要真实 id：先从 list 输出解析。
    let list_output = {
        let mut list = Command::cargo_bin("melo").unwrap();
        list.env("MELO_BASE_URL", &base_url)
            .env("MELO_API_TOKEN", "cli+test&auth");
        list.args(["library", "list"]);
        String::from_utf8(list.output().unwrap().stdout).unwrap()
    };
    let list_json: serde_json::Value = serde_json::from_str(&list_output).unwrap();
    let song_id = list_json["items"][0]["id"].as_i64().unwrap();

    let mut show = Command::cargo_bin("melo").unwrap();
    show.env("MELO_BASE_URL", &base_url)
        .env("MELO_API_TOKEN", "cli+test&auth");
    show.args(["library", "show", &song_id.to_string()]);
    show.assert()
        .success()
        .stdout(predicate::str::contains("blue-bird.mp3"));

    let mut stats = Command::cargo_bin("melo").unwrap();
    stats
        .env("MELO_BASE_URL", &base_url)
        .env("MELO_API_TOKEN", "cli+test&auth");
    stats.args(["library", "stats"]);
    stats
        .assert()
        .success()
        .stdout(predicate::str::contains("\"songs\""));
}

#[test]
fn cli_library_help_lists_subcommands() {
    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.args(["library", "--help"]);
    cmd.assert()
        .success()
        .stdout(predicate::str::contains("scan"))
        .stdout(predicate::str::contains("list"))
        .stdout(predicate::str::contains("search"))
        .stdout(predicate::str::contains("show"))
        .stdout(predicate::str::contains("stats"))
        .stdout(predicate::str::contains("melo library scan D:/Music"));
}

/// 防止未使用 PathBuf 导入在某些工具链告警。
#[allow(dead_code)]
fn _path_anchor() -> PathBuf {
    PathBuf::from(".")
}
