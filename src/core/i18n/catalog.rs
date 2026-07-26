use std::collections::HashMap;

use clap::Command;

use super::locale::normalize_locale;

/// 一份 locale 的帮助文案表。
#[derive(Debug, Clone)]
pub struct Catalog {
    /// 归一化 locale 标签。
    pub locale: String,
    /// key → 文案。
    messages: HashMap<String, String>,
    /// 英文 fallback 表。
    fallback: HashMap<String, String>,
}

impl Catalog {
    /// 查询文案；缺失时回退英文，再回退返回 key 本身。
    ///
    /// # 参数
    /// - `key`：文案 key
    ///
    /// # 返回值
    /// - `&str`：本地化文案
    pub fn t<'a>(&'a self, key: &'a str) -> &'a str {
        self.messages
            .get(key)
            .or_else(|| self.fallback.get(key))
            .map(String::as_str)
            .unwrap_or(key)
    }

    /// 带参数的简单替换：`{name}` → value。
    ///
    /// # 参数
    /// - `key`：文案 key
    /// - `pairs`：替换对
    ///
    /// # 返回值
    /// - `String`：渲染后文案
    pub fn t_fmt(&self, key: &str, pairs: &[(&str, &str)]) -> String {
        let mut out = self.t(key).to_string();
        for (name, value) in pairs {
            out = out.replace(&format!("{{{name}}}"), value);
        }
        out
    }
}

/// 加载指定 locale 的 catalog（内嵌资源）。
///
/// # 参数
/// - `locale`：目标 locale（建议已归一化）
///
/// # 返回值
/// - `Catalog`：文案表
pub fn load_catalog(locale: &str) -> Catalog {
    let locale = normalize_locale(locale).unwrap_or_else(|| "en".to_string());
    let fallback = parse_locale_toml(include_str!("../../../locales/en.toml"));
    let messages = if locale == "en" {
        fallback.clone()
    } else {
        let raw = match locale.as_str() {
            "zh-CN" => include_str!("../../../locales/zh-CN.toml"),
            "ja" => include_str!("../../../locales/ja.toml"),
            _ => include_str!("../../../locales/en.toml"),
        };
        parse_locale_toml(raw)
    };
    Catalog {
        locale,
        messages,
        fallback,
    }
}

/// 将 catalog 中的 CLI help 文案应用到 clap `Command` 树。
///
/// 仅覆盖 about / long_about / after_help；命令名与参数名保持英文不变。
///
/// # 参数
/// - `cmd`：根命令
/// - `catalog`：文案表
///
/// # 返回值
/// - 无
pub fn apply_cli_help(cmd: &mut Command, catalog: &Catalog) {
    apply_command_help(cmd, "cli", catalog);
}

fn apply_command_help(cmd: &mut Command, prefix: &str, catalog: &Catalog) {
    if let Some(about) = catalog
        .messages
        .get(&format!("{prefix}.about"))
        .or_else(|| catalog.fallback.get(&format!("{prefix}.about")))
    {
        *cmd = std::mem::take(cmd).about(about.clone());
    }
    if let Some(long_about) = catalog
        .messages
        .get(&format!("{prefix}.long_about"))
        .or_else(|| catalog.fallback.get(&format!("{prefix}.long_about")))
    {
        *cmd = std::mem::take(cmd).long_about(long_about.clone());
    }
    if let Some(after_help) = catalog
        .messages
        .get(&format!("{prefix}.after_help"))
        .or_else(|| catalog.fallback.get(&format!("{prefix}.after_help")))
    {
        *cmd = std::mem::take(cmd).after_help(after_help.clone());
    }

    let sub_names: Vec<String> = cmd
        .get_subcommands()
        .map(|sub| sub.get_name().to_string())
        .collect();
    for name in sub_names {
        let child_prefix = format!("{prefix}.{name}");
        if let Some(sub) = cmd.find_subcommand_mut(&name) {
            apply_command_help(sub, &child_prefix, catalog);
        }
    }
}

fn parse_locale_toml(raw: &str) -> HashMap<String, String> {
    let value: toml::Value = toml::from_str(raw).unwrap_or_else(|err| {
        panic!("invalid locale toml: {err}");
    });
    let mut out = HashMap::new();
    flatten_toml("", &value, &mut out);
    out
}

fn flatten_toml(prefix: &str, value: &toml::Value, out: &mut HashMap<String, String>) {
    match value {
        toml::Value::Table(table) => {
            for (key, child) in table {
                let next = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                flatten_toml(&next, child, out);
            }
        }
        toml::Value::String(text) => {
            out.insert(prefix.to_string(), text.clone());
        }
        _ => {}
    }
}
