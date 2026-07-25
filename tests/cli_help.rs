use assert_cmd::Command;
use predicates::prelude::*;

/// 构造强制英文 locale 的 melo 命令，避免宿主 LANG 影响 help 断言。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `Command`：已配置环境的 assert_cmd 命令
fn melo_en() -> Command {
    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.env_remove("LC_ALL").env("LANG", "en_US.UTF-8");
    cmd
}

#[test]
fn cli_help_lists_core_commands_and_examples() {
    let mut cmd = melo_en();
    cmd.arg("--help");

    cmd.assert()
        .success()
        .stdout(predicate::str::contains("daemon"))
        .stdout(predicate::str::contains("library"))
        .stdout(predicate::str::contains("playlist"))
        .stdout(predicate::str::contains("queue"))
        .stdout(predicate::str::contains("tui"))
        .stdout(predicate::str::contains("status"))
        .stdout(predicate::str::contains(
            "Daemon-backed local music library manager",
        ))
        .stdout(predicate::str::contains("Examples:"))
        .stdout(predicate::str::contains("melo status"));
}

#[test]
fn library_help_describes_scan_and_organize_boundaries() {
    let mut cmd = melo_en();
    cmd.arg("library").arg("--help");

    cmd.assert()
        .success()
        .stdout(predicate::str::contains(
            "Scan, inspect, and organize library content",
        ))
        .stdout(predicate::str::contains("melo library scan D:/Music"))
        .stdout(predicate::str::contains("melo library organize --preview"));
}

#[test]
fn playlist_help_includes_maintenance_examples() {
    let mut cmd = melo_en();
    cmd.arg("playlist").arg("--help");

    cmd.assert()
        .success()
        .stdout(predicate::str::contains("melo playlist create Favorites"))
        .stdout(predicate::str::contains(
            "melo playlist load Favorites --play",
        ))
        .stdout(predicate::str::contains(
            "melo playlist promote D:/Music/blue-bird.mp3 Favorites",
        ))
        .stdout(predicate::str::contains("melo playlist cleanup"));
}

#[test]
fn playlist_help_mentions_promote_and_cleanup() {
    let mut cmd = melo_en();
    cmd.arg("playlist").arg("--help");

    cmd.assert()
        .success()
        .stdout(predicate::str::contains("promote"))
        .stdout(predicate::str::contains("cleanup"));
}

#[test]
fn db_help_includes_maintenance_examples() {
    let mut cmd = melo_en();
    cmd.arg("db").arg("--help");

    cmd.assert()
        .success()
        .stdout(predicate::str::contains("melo db doctor"))
        .stdout(predicate::str::contains("melo db backup ./backup/melo.db"));
}

#[test]
fn cli_help_lists_structured_player_command() {
    let mut cmd = melo_en();
    cmd.arg("--help");

    cmd.assert()
        .success()
        .stdout(predicate::str::contains("player"))
        .stdout(predicate::str::contains(
            "Inspect or control advanced player state",
        ));
}

#[test]
fn daemon_help_lists_management_commands_and_flags() {
    let mut cmd = melo_en();
    cmd.arg("daemon").arg("--help");

    cmd.assert()
        .success()
        .stdout(predicate::str::contains("start"))
        .stdout(predicate::str::contains("status"))
        .stdout(predicate::str::contains("stop"))
        .stdout(predicate::str::contains("restart"))
        .stdout(predicate::str::contains("logs"))
        .stdout(predicate::str::contains("docs"))
        .stdout(predicate::str::contains("doctor"))
        .stdout(predicate::str::contains("ps"));
}

#[test]
fn root_help_lists_global_logging_flags() {
    let mut cmd = melo_en();
    cmd.arg("--help");

    cmd.assert()
        .success()
        .stdout(predicate::str::contains("--verbose"))
        .stdout(predicate::str::contains("--log-level"))
        .stdout(predicate::str::contains("--no-log-prefix"))
        .stdout(predicate::str::contains("--daemon-log-level"));
}
