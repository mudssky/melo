use ratatui::layout::{Constraint, Direction, Layout, Rect};

use crate::core::i18n::{Catalog, catalog_from_config};

/// 返回帮助弹窗的默认文案。
///
/// # 参数
/// - `keymap`：当前生效的 keymap 解析器
/// - `catalog`：i18n 文案表
///
/// # 返回值
/// - `Vec<String>`：帮助提示列表
pub fn help_lines_for(keymap: &crate::tui::keymap::Keymap, catalog: &Catalog) -> Vec<String> {
    vec![
        format!(
            "{} {}",
            keymap.describe(crate::tui::event::ActionId::FocusNext),
            catalog.t("tui.help.focus_next")
        ),
        format!(
            "{} {}",
            keymap.describe(crate::tui::event::ActionId::Activate),
            catalog.t("tui.help.activate")
        ),
        format!(
            "{} {}",
            keymap.describe(crate::tui::event::ActionId::CycleRepeatMode),
            catalog.t("tui.help.cycle_repeat")
        ),
        format!(
            "{} {}",
            keymap.describe(crate::tui::event::ActionId::ToggleShuffle),
            catalog.t("tui.help.toggle_shuffle")
        ),
        format!(
            "{} {}",
            keymap.describe(crate::tui::event::ActionId::TogglePlayback),
            catalog.t("tui.help.toggle_playback")
        ),
        format!(
            "{} {}",
            keymap.describe(crate::tui::event::ActionId::OpenHelp),
            catalog.t("tui.help.open_help")
        ),
        format!(
            "{} {}",
            keymap.describe(crate::tui::event::ActionId::Quit),
            catalog.t("tui.help.quit")
        ),
    ]
}

/// 返回默认 keymap 与当前 locale 下的帮助文案。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `Vec<String>`：帮助提示列表
pub fn help_lines() -> Vec<String> {
    let keymap = crate::tui::keymap::Keymap::default();
    let config_locale = crate::core::config::settings::Settings::load()
        .ok()
        .and_then(|settings| settings.cli.locale);
    let catalog = catalog_from_config(config_locale.as_deref());
    help_lines_for(&keymap, &catalog)
}

/// 计算帮助弹层的居中显示区域。
///
/// # 参数
/// - `area`：当前终端可用区域
///
/// # 返回值
/// - `Rect`：弹层矩形区域
pub fn centered_area(area: Rect) -> Rect {
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage(20),
            Constraint::Percentage(60),
            Constraint::Percentage(20),
        ])
        .split(area);
    let horizontal = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(15),
            Constraint::Percentage(70),
            Constraint::Percentage(15),
        ])
        .split(vertical[1]);
    horizontal[1]
}
