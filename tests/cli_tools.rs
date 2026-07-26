use assert_cmd::Command;
use predicates::prelude::*;

/// `melo tools --format json` 输出可 jq 的 catalog envelope。
#[test]
fn tools_format_json_is_parseable_catalog() {
    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.args(["--format", "json", "tools"]);

    let assert = cmd.assert().success();
    let stdout = String::from_utf8_lossy(&assert.get_output().stdout);
    let value: serde_json::Value =
        serde_json::from_str(stdout.lines().next().expect("stdout json")).expect("catalog json");

    assert_eq!(value["ok"], true);
    assert_eq!(value["version"], 1);
    let tools = value["tools"].as_array().expect("tools array");
    assert!(tools.len() >= 10);

    let names: Vec<&str> = tools
        .iter()
        .filter_map(|item| item["name"].as_str())
        .collect();
    assert!(names.contains(&"play"));
    assert!(names.contains(&"status"));
    assert!(names.contains(&"library.scan"));
    assert!(names.contains(&"next"));
    assert!(names.contains(&"db.query"));
}

/// next 的 starts_server_audio 必须为 true。
#[test]
fn tools_catalog_marks_next_as_starting_server_audio() {
    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.args(["tools", "--format", "json"]);

    let assert = cmd.assert().success();
    let stdout = String::from_utf8_lossy(&assert.get_output().stdout);
    let value: serde_json::Value =
        serde_json::from_str(stdout.lines().next().expect("stdout json")).expect("catalog json");
    let tools = value["tools"].as_array().expect("tools");
    let next = tools
        .iter()
        .find(|item| item["name"] == "next")
        .expect("next tool");
    assert_eq!(next["starts_server_audio"], true);
    assert_eq!(next["needs_daemon"], true);
}

/// queue.select 预留行：不出声。
#[test]
fn tools_catalog_marks_queue_select_without_server_audio() {
    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.args(["--json", "tools"]);

    let assert = cmd.assert().success();
    let stdout = String::from_utf8_lossy(&assert.get_output().stdout);
    let value: serde_json::Value =
        serde_json::from_str(stdout.lines().next().expect("stdout json")).expect("catalog json");
    let tools = value["tools"].as_array().expect("tools");
    let select = tools
        .iter()
        .find(|item| item["name"] == "queue.select")
        .expect("queue.select");
    assert_eq!(select["starts_server_audio"], false);
    assert_eq!(select["mutates_queue"], false);
    assert_eq!(select["openapi_path"], "/api/queue/select");
}

/// db.query 为 maintenance + local_only。
#[test]
fn tools_catalog_marks_db_query_maintenance() {
    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.args(["--format", "json", "tools"]);

    let assert = cmd
        .assert()
        .success()
        .stdout(predicate::str::contains("db.query"));
    let stdout = String::from_utf8_lossy(&assert.get_output().stdout);
    let value: serde_json::Value =
        serde_json::from_str(stdout.lines().next().expect("stdout json")).expect("catalog json");
    let query = value["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .find(|item| item["name"] == "db.query")
        .expect("db.query");
    assert_eq!(query["danger_level"], "maintenance");
    assert_eq!(query["local_only"], true);
    assert_eq!(query["needs_daemon"], false);
}

/// help 列表应出现 tools 子命令。
#[test]
fn root_help_lists_tools_command() {
    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.env_remove("LC_ALL").env("LANG", "en_US.UTF-8");
    cmd.arg("--help");

    cmd.assert()
        .success()
        .stdout(predicate::str::contains("tools"));
}
