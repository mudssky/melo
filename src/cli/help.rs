use clap::{CommandFactory, FromArgMatches};

use crate::cli::args::CliArgs;
use crate::core::error::{MeloError, MeloResult};
use crate::core::i18n::{apply_cli_help, catalog_from_config};

/// 按当前 locale 动态覆盖 help 文案后解析 CLI 参数。
///
/// # 参数
/// - `raw_args`：原始参数（含 argv0）
///
/// # 返回值
/// - `MeloResult<CliArgs>`：解析结果
pub fn parse_cli_args<I, T>(raw_args: I) -> MeloResult<CliArgs>
where
    I: IntoIterator<Item = T>,
    T: Into<std::ffi::OsString> + Clone,
{
    let config_locale = crate::core::config::settings::Settings::load()
        .ok()
        .and_then(|settings| settings.cli.locale);
    let catalog = catalog_from_config(config_locale.as_deref());
    let mut command = CliArgs::command();
    apply_cli_help(&mut command, &catalog);
    // clap 对 --help / --version 会返回 DisplayHelp/DisplayVersion；
    // 必须走 err.exit() 才能保持与 parse_from 相同的 0 退出码与输出。
    let matches = match command.try_get_matches_from(raw_args) {
        Ok(matches) => matches,
        Err(err) => err.exit(),
    };
    CliArgs::from_arg_matches(&matches).map_err(|err| MeloError::Message(err.to_string()))
}

/// 渲染指定 locale 下的根命令 `--help` 文本（测试用）。
///
/// # 参数
/// - `locale`：目标 locale
///
/// # 返回值
/// - `String`：help 全文
pub fn render_root_help_for_locale(locale: &str) -> String {
    let catalog = crate::core::i18n::catalog_for(locale);
    let mut command = CliArgs::command();
    apply_cli_help(&mut command, &catalog);
    command.render_help().to_string()
}
