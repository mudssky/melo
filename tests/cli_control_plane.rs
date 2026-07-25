use assert_cmd::Command;
use predicates::prelude::*;
use tempfile::tempdir;
use tokio::net::TcpListener;

/// 把路径写成 TOML 双引号字符串可用的形式。
///
/// # 参数
/// - `path`：原始路径
///
/// # 返回值
/// - `String`：TOML 友好路径
fn path_for_toml(path: &std::path::Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// config show 输出脱敏后的生效配置。
#[test]
fn config_show_prints_public_settings() {
    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.toml");
    let db_path = temp.path().join("melo.db");
    std::fs::write(
        &config_path,
        format!(
            r#"
[database]
path = "{}"

[daemon]
host = "127.0.0.1"
base_port = 38123
"#,
            path_for_toml(&db_path)
        ),
    )
    .unwrap();

    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.env("MELO_CONFIG_PATH", &config_path);
    cmd.args(["config", "show"]);

    cmd.assert()
        .success()
        .stdout(predicate::str::contains("database"))
        .stdout(predicate::str::contains("daemon"))
        .stdout(predicate::str::contains("player"));
}

/// config validate 在合法配置下返回 ok。
#[test]
fn config_validate_accepts_valid_settings() {
    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.toml");
    let db_path = temp.path().join("melo.db");
    std::fs::write(
        &config_path,
        format!(
            r#"
[database]
path = "{}"
"#,
            path_for_toml(&db_path)
        ),
    )
    .unwrap();

    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.env("MELO_CONFIG_PATH", &config_path);
    cmd.args(["config", "validate"]);

    cmd.assert()
        .success()
        .stdout(predicate::str::contains("ok"));
}

/// config edit 在非 TTY 下打印配置路径而不阻塞。
#[test]
fn config_edit_prints_path_without_tty() {
    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.toml");

    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.env("MELO_CONFIG_PATH", &config_path);
    cmd.args(["config", "edit"]);

    cmd.assert()
        .success()
        .stdout(predicate::str::contains("config.toml"));
    assert!(config_path.exists());
}

/// db init / migrate 创建 schema 并输出 ok。
#[test]
fn db_init_and_migrate_print_ok() {
    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.toml");
    let db_path = temp.path().join("nested/melo.db");
    std::fs::write(
        &config_path,
        format!(
            r#"
[database]
path = "{}"
"#,
            path_for_toml(&db_path)
        ),
    )
    .unwrap();

    let mut init = Command::cargo_bin("melo").unwrap();
    init.env("MELO_CONFIG_PATH", &config_path);
    init.args(["db", "init"]);
    init.assert()
        .success()
        .stdout(predicate::str::contains("ok"));
    assert!(db_path.exists());

    let mut migrate = Command::cargo_bin("melo").unwrap();
    migrate.env("MELO_CONFIG_PATH", &config_path);
    migrate.args(["db", "migrate"]);
    migrate
        .assert()
        .success()
        .stdout(predicate::str::contains("ok"));
}

/// db doctor 在库可访问时返回 ok=true。
#[test]
fn db_doctor_reports_healthy_database() {
    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.toml");
    let db_path = temp.path().join("doctor.db");
    std::fs::write(
        &config_path,
        format!(
            r#"
[database]
path = "{}"
"#,
            path_for_toml(&db_path)
        ),
    )
    .unwrap();

    let mut init = Command::cargo_bin("melo").unwrap();
    init.env("MELO_CONFIG_PATH", &config_path);
    init.args(["db", "init"]);
    init.assert().success();

    let mut doctor = Command::cargo_bin("melo").unwrap();
    doctor.env("MELO_CONFIG_PATH", &config_path);
    doctor.args(["db", "doctor"]);
    doctor
        .assert()
        .success()
        .stdout(predicate::str::contains("\"ok\": true"))
        .stdout(predicate::str::contains("doctor.db"));
}

/// player seek 将目标转发到 daemon 并打印快照。
#[tokio::test(flavor = "multi_thread")]
async fn player_seek_command_prints_updated_snapshot() {
    let app = melo::daemon::app::test_router().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let client = reqwest::Client::new();
    let base = format!("http://{addr}");
    let add = client
        .post(format!("{base}/api/queue/add"))
        .json(&serde_json::json!({
            "items": [{
                "song_id": 9,
                "path": "tests/fixtures/full_test.mp3",
                "title": "Blue Bird",
                "duration_seconds": 212.0
            }]
        }))
        .send()
        .await
        .unwrap();
    assert!(add.status().is_success());
    let play = client
        .post(format!("{base}/api/queue/play"))
        .json(&serde_json::json!({ "index": 0 }))
        .send()
        .await
        .unwrap();
    assert!(play.status().is_success());

    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.env("MELO_BASE_URL", &base);
    cmd.args(["player", "seek", "30"]);

    cmd.assert()
        .success()
        .stdout(predicate::str::contains("position_seconds"))
        .stdout(predicate::str::contains("30"));
}

/// queue add 通过 song id 追加到 daemon 队列。
#[tokio::test(flavor = "multi_thread")]
async fn queue_add_command_appends_songs_by_id() {
    let temp = tempdir().unwrap();
    let config_path = temp.path().join("config.toml");
    let db_path = temp.path().join("queue-add.db");
    std::fs::write(
        &config_path,
        format!(
            r#"
[database]
path = "{}"
"#,
            path_for_toml(&db_path)
        ),
    )
    .unwrap();

    // 先建库并写入一首歌，供 queue add 按 id 解析。
    let settings = melo::core::config::settings::Settings::load_from_path(&config_path).unwrap();
    melo::core::db::bootstrap::DatabaseBootstrap::new(&settings)
        .init()
        .await
        .unwrap();
    let library = melo::domain::library::service::LibraryService::with_lofty(settings);
    let song_id = library
        .ensure_song_id_for_path(std::path::Path::new("tests/fixtures/full_test.mp3"))
        .await
        .unwrap();

    let app = melo::daemon::app::test_router_with_settings(
        melo::core::config::settings::Settings::load_from_path(&config_path).unwrap(),
    )
    .await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.env("MELO_CONFIG_PATH", &config_path);
    cmd.env("MELO_BASE_URL", format!("http://{addr}"));
    cmd.args(["queue", "add", &song_id.to_string()]);

    cmd.assert()
        .success()
        .stdout(predicate::str::contains("queue_len"))
        .stdout(predicate::str::contains("1"));
}
