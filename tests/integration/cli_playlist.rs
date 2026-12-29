use assert_cmd::Command;
use predicates::prelude::*;
use tokio::net::TcpListener;

/// 启动带临时库的测试 daemon。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `(String, melo::test_support::TestHarness)`：基地址与 harness
async fn spawn_playlist_daemon() -> (String, melo::test_support::TestHarness) {
    let harness = melo::test_support::TestHarness::new().await;
    harness
        .seed_song("Brave Shine", "Aimer", "Brave Shine", 2015)
        .await;
    harness
        .seed_song("I beg you", "Aimer", "Penny Rain", 2019)
        .await;
    harness
        .write_config(
            r#"
        [playlists.smart.aimer]
        query = 'artist:"Aimer"'
        "#,
        )
        .await;

    let one_path = harness.write_song_file("audio/one.flac").await;
    let two_path = harness.write_song_file("audio/two.flac").await;
    let pool = melo::core::db::connection::connect(&harness.settings)
        .await
        .unwrap();
    sqlx::query("UPDATE songs SET path = ? WHERE id = 1")
        .bind(one_path.to_string_lossy().to_string())
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE songs SET path = ? WHERE id = 2")
        .bind(two_path.to_string_lossy().to_string())
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;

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
async fn cli_playlist_crud_load_preview_and_sync() {
    let (base_url, _harness) = spawn_playlist_daemon().await;

    let mut create = Command::cargo_bin("melo").unwrap();
    create
        .env("MELO_BASE_URL", &base_url)
        .env("MELO_API_TOKEN", "cli+test&auth");
    create.args(["playlist", "create", "Favorites", "--desc", "top"]);
    create
        .assert()
        .success()
        .stdout(predicate::str::contains("Favorites"));

    let mut add = Command::cargo_bin("melo").unwrap();
    add.env("MELO_BASE_URL", &base_url)
        .env("MELO_API_TOKEN", "cli+test&auth");
    add.args(["playlist", "add", "Favorites", "1", "2"]);
    add.assert()
        .success()
        .stdout(predicate::str::contains("\"affected\": 2"));

    let mut list = Command::cargo_bin("melo").unwrap();
    list.env("MELO_BASE_URL", &base_url)
        .env("MELO_API_TOKEN", "cli+test&auth");
    list.args(["playlist", "list"]);
    list.assert()
        .success()
        .stdout(predicate::str::contains("Favorites"))
        .stdout(predicate::str::contains("\"kind\": \"static\""))
        .stdout(predicate::str::contains("aimer"))
        .stdout(predicate::str::contains("\"kind\": \"smart\""));

    let mut show = Command::cargo_bin("melo").unwrap();
    show.env("MELO_BASE_URL", &base_url)
        .env("MELO_API_TOKEN", "cli+test&auth");
    show.args(["playlist", "show", "Favorites"]);
    show.assert()
        .success()
        .stdout(predicate::str::contains("Brave Shine"))
        .stdout(predicate::str::contains("\"count\": 2"));

    let mut preview = Command::cargo_bin("melo").unwrap();
    preview
        .env("MELO_BASE_URL", &base_url)
        .env("MELO_API_TOKEN", "cli+test&auth");
    preview.args(["playlist", "preview", "Favorites"]);
    preview
        .assert()
        .success()
        .stdout(predicate::str::contains("I beg you"));

    let mut rename = Command::cargo_bin("melo").unwrap();
    rename
        .env("MELO_BASE_URL", &base_url)
        .env("MELO_API_TOKEN", "cli+test&auth");
    rename.args(["playlist", "rename", "Favorites", "Loved"]);
    rename
        .assert()
        .success()
        .stdout(predicate::str::contains("Loved"));

    let mut remove = Command::cargo_bin("melo").unwrap();
    remove
        .env("MELO_BASE_URL", &base_url)
        .env("MELO_API_TOKEN", "cli+test&auth");
    remove.args(["playlist", "remove", "Loved", "2"]);
    remove
        .assert()
        .success()
        .stdout(predicate::str::contains("\"affected\": 1"));

    let mut load = Command::cargo_bin("melo").unwrap();
    load.env("MELO_BASE_URL", &base_url)
        .env("MELO_API_TOKEN", "cli+test&auth");
    load.args(["playlist", "load", "Loved", "--replace", "--play"]);
    load.assert()
        .success()
        .stdout(predicate::str::contains("\"mode\": \"replace\""))
        .stdout(predicate::str::contains("\"played\": true"));

    let mut sync = Command::cargo_bin("melo").unwrap();
    sync.env("MELO_BASE_URL", &base_url)
        .env("MELO_API_TOKEN", "cli+test&auth");
    sync.args(["playlist", "sync"]);
    sync.assert()
        .success()
        .stdout(predicate::str::contains("\"noop\": false"))
        .stdout(predicate::str::contains("\"kind\": \"smart\""))
        .stdout(predicate::str::contains("\"added\": 2"))
        .stdout(predicate::str::contains("\"message\": \"synced\""));

    let mut delete = Command::cargo_bin("melo").unwrap();
    delete
        .env("MELO_BASE_URL", &base_url)
        .env("MELO_API_TOKEN", "cli+test&auth");
    delete.args(["playlist", "delete", "Loved"]);
    delete
        .assert()
        .success()
        .stdout(predicate::str::contains("Loved"));
}

#[test]
fn cli_playlist_help_lists_management_subcommands() {
    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.arg("playlist").arg("--help");
    cmd.assert()
        .success()
        .stdout(predicate::str::contains("list"))
        .stdout(predicate::str::contains("create"))
        .stdout(predicate::str::contains("load"))
        .stdout(predicate::str::contains("sync"))
        .stdout(predicate::str::contains("promote"))
        .stdout(predicate::str::contains("cleanup"));
}
