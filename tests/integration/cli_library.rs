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
        .stdout(predicate::str::contains("sidecars"))
        .stdout(predicate::str::contains("overlays"))
        .stdout(predicate::str::contains("melo library scan D:/Music"));
}

#[tokio::test(flavor = "multi_thread")]
async fn cli_library_sidecars_and_overlays_commands() {
    let harness = melo::test_support::TestHarness::new().await;
    let music_dir = harness.root.path().join("music");
    std::fs::create_dir_all(&music_dir).unwrap();
    let fixture_mp3 =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/full_test.mp3");
    let track_path = music_dir.join("CLI-Track.mp3");
    std::fs::copy(&fixture_mp3, &track_path).unwrap();
    std::fs::write(
        music_dir.join("CLI-Track.lrc"),
        "[00:01.00]CLI sidecar lyric",
    )
    .unwrap();

    let mut settings = harness.settings.clone();
    settings.auth.enabled = true;
    settings.auth.token = "cli-sidecar-token".into();
    let app = melo::daemon::app::test_router_with_settings(settings).await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let base_url = format!("http://{addr}");

    // 1. 扫描入库并拿到 song_id
    let mut scan = Command::cargo_bin("melo").unwrap();
    scan.env("MELO_BASE_URL", &base_url)
        .env("MELO_API_TOKEN", "cli-sidecar-token")
        .args(["library", "scan", &music_dir.to_string_lossy()]);
    scan.assert().success();

    let list_out = {
        let mut cmd = Command::cargo_bin("melo").unwrap();
        cmd.env("MELO_BASE_URL", &base_url)
            .env("MELO_API_TOKEN", "cli-sidecar-token")
            .args(["library", "list", "--format", "json"]);
        String::from_utf8(cmd.output().unwrap().stdout).unwrap()
    };
    let song_id = serde_json::from_str::<serde_json::Value>(&list_out).unwrap()["items"][0]["id"]
        .as_i64()
        .unwrap();

    // 2. melo library sidecars scan --format json
    let sc_scan_out = {
        let mut cmd = Command::cargo_bin("melo").unwrap();
        cmd.env("MELO_BASE_URL", &base_url)
            .env("MELO_API_TOKEN", "cli-sidecar-token")
            .args([
                "library", "sidecars", "scan", "--limit", "50", "--format", "json",
            ]);
        let out = cmd.output().unwrap();
        assert!(
            out.status.success(),
            "stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    let sc_scan_json: serde_json::Value = serde_json::from_str(&sc_scan_out).unwrap();
    assert_eq!(sc_scan_json["candidate_count"], 1);
    assert_eq!(sc_scan_json["lyrics_sidecar_count"], 1);

    // 3. melo library sidecars pack --dry-run --after keep --format json
    let before_bytes = std::fs::read(&track_path).unwrap();
    let sc_dry_out = {
        let mut cmd = Command::cargo_bin("melo").unwrap();
        cmd.env("MELO_BASE_URL", &base_url)
            .env("MELO_API_TOKEN", "cli-sidecar-token")
            .args([
                "library",
                "sidecars",
                "pack",
                "--song-id",
                &song_id.to_string(),
                "--dry-run",
                "--after",
                "keep",
                "--overwrite-embedded",
                "--format",
                "json",
            ]);
        let out = cmd.output().unwrap();
        assert!(
            out.status.success(),
            "stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    let sc_dry_json: serde_json::Value = serde_json::from_str(&sc_dry_out).unwrap();
    assert_eq!(sc_dry_json["dry_run"], true);
    assert_eq!(sc_dry_json["packed_songs"], 1);
    assert_eq!(std::fs::read(&track_path).unwrap(), before_bytes);

    // 4. 正式 melo library sidecars pack --after keep --format json
    let sc_pack_out = {
        let mut cmd = Command::cargo_bin("melo").unwrap();
        cmd.env("MELO_BASE_URL", &base_url)
            .env("MELO_API_TOKEN", "cli-sidecar-token")
            .args([
                "library",
                "sidecars",
                "pack",
                "--song-id",
                &song_id.to_string(),
                "--after",
                "keep",
                "--overwrite-embedded",
                "--format",
                "json",
            ]);
        let out = cmd.output().unwrap();
        assert!(
            out.status.success(),
            "stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    let sc_pack_json: serde_json::Value = serde_json::from_str(&sc_pack_out).unwrap();
    assert_eq!(sc_pack_json["packed_songs"], 1);
    assert!(music_dir.join("CLI-Track.lrc").is_file());

    // 5. 写入基础元数据覆盖层并通过 melo library overlays list / writeback --dry-run / writeback 验证
    let http = reqwest::Client::new();
    let patch_resp = http
        .patch(format!("{base_url}/api/library/songs/{song_id}/tags"))
        .bearer_auth("cli-sidecar-token")
        .json(&serde_json::json!({
            "title": "CLI Overlay Title",
            "strategy": "overlay"
        }))
        .send()
        .await
        .unwrap();
    assert!(patch_resp.status().is_success());

    let ov_list_out = {
        let mut cmd = Command::cargo_bin("melo").unwrap();
        cmd.env("MELO_BASE_URL", &base_url)
            .env("MELO_API_TOKEN", "cli-sidecar-token")
            .args(["library", "overlays", "list", "--format", "json"]);
        let out = cmd.output().unwrap();
        assert!(
            out.status.success(),
            "stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    let ov_list_json: serde_json::Value = serde_json::from_str(&ov_list_out).unwrap();
    assert_eq!(ov_list_json["total_songs"], 1);
    assert_eq!(ov_list_json["items"][0]["has_metadata_overlay"], true);

    let ov_dry_out = {
        let mut cmd = Command::cargo_bin("melo").unwrap();
        cmd.env("MELO_BASE_URL", &base_url)
            .env("MELO_API_TOKEN", "cli-sidecar-token")
            .args([
                "library",
                "overlays",
                "writeback",
                "--dry-run",
                "--format",
                "json",
            ]);
        let out = cmd.output().unwrap();
        assert!(
            out.status.success(),
            "stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    let ov_dry_json: serde_json::Value = serde_json::from_str(&ov_dry_out).unwrap();
    assert_eq!(ov_dry_json["dry_run"], true);
    assert_eq!(ov_dry_json["written_songs"], 1);

    let ov_wb_out = {
        let mut cmd = Command::cargo_bin("melo").unwrap();
        cmd.env("MELO_BASE_URL", &base_url)
            .env("MELO_API_TOKEN", "cli-sidecar-token")
            .args([
                "library",
                "overlays",
                "writeback",
                "--song-id",
                &song_id.to_string(),
                "--format",
                "json",
            ]);
        let out = cmd.output().unwrap();
        assert!(
            out.status.success(),
            "stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    let ov_wb_json: serde_json::Value = serde_json::from_str(&ov_wb_out).unwrap();
    assert_eq!(ov_wb_json["dry_run"], false);
    assert_eq!(ov_wb_json["written_songs"], 1);
    assert_eq!(ov_wb_json["items"][0]["wrote_metadata"], true);
}

/// 防止未使用 PathBuf 导入在某些工具链告警。
#[allow(dead_code)]
fn _path_anchor() -> PathBuf {
    PathBuf::from(".")
}
