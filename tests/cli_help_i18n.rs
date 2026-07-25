use assert_cmd::Command;
use predicates::prelude::*;

#[test]
fn cli_help_default_english_still_lists_core_commands() {
    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.env_remove("LC_ALL")
        .env("LANG", "en_US.UTF-8")
        .arg("--help");

    cmd.assert()
        .success()
        .stdout(predicate::str::contains("daemon"))
        .stdout(predicate::str::contains("library"))
        .stdout(predicate::str::contains(
            "Daemon-backed local music library manager",
        ));
}

#[test]
fn cli_help_zh_cn_uses_chinese_about() {
    let help = melo::cli::help::render_root_help_for_locale("zh-CN");
    assert!(
        help.contains("基于 daemon 的本地音乐库管理器"),
        "zh-CN root help missing Chinese about: {help}"
    );
    // 命令名保持英文
    assert!(help.contains("daemon"));
    assert!(help.contains("library"));
}

#[test]
fn cli_help_ja_uses_japanese_about() {
    let help = melo::cli::help::render_root_help_for_locale("ja");
    assert!(
        help.contains("デーモン連携"),
        "ja root help missing Japanese about: {help}"
    );
}

#[test]
fn cli_help_unknown_locale_falls_back_to_english() {
    let help = melo::cli::help::render_root_help_for_locale("xx-YY");
    assert!(help.contains("Daemon-backed local music library manager"));
}
