#[test]
fn tui_help_lines_follow_locale_catalog() {
    let keymap = melo::tui::keymap::Keymap::default();
    let zh = melo::core::i18n::catalog_for("zh-CN");
    let en = melo::core::i18n::catalog_for("en");

    let zh_lines = melo::tui::ui::popup::help_lines_for(&keymap, &zh);
    let en_lines = melo::tui::ui::popup::help_lines_for(&keymap, &en);

    assert!(
        zh_lines.iter().any(|line| line.contains("切换焦点")),
        "zh help should contain Chinese labels: {zh_lines:?}"
    );
    assert!(
        en_lines.iter().any(|line| line.contains("switch focus")),
        "en help should contain English labels: {en_lines:?}"
    );
}
