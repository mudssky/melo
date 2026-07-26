//! 帮助文案 i18n：locale 解析、资源加载与 clap/TUI 查询。

mod catalog;
mod locale;

pub use catalog::{Catalog, apply_cli_help, load_catalog};
pub use locale::{normalize_locale, resolve_locale};

/// 按配置与环境解析 locale 并加载 catalog。
///
/// # 参数
/// - `config_locale`：配置文件中的 `cli.locale`，可为空
///
/// # 返回值
/// - `Catalog`：已加载的文案表
pub fn catalog_from_config(config_locale: Option<&str>) -> Catalog {
    let env = std::env::var("LC_ALL")
        .ok()
        .or_else(|| std::env::var("LANG").ok());
    let locale = resolve_locale(config_locale, env.as_deref()).unwrap_or_else(|| "en".to_string());
    load_catalog(&locale)
}

/// 测试/显式场景：按 locale 新建 catalog。
///
/// # 参数
/// - `locale`：目标 locale
///
/// # 返回值
/// - `Catalog`：文案表
pub fn catalog_for(locale: &str) -> Catalog {
    load_catalog(&normalize_locale(locale).unwrap_or_else(|| "en".to_string()))
}

#[cfg(test)]
mod tests;
