/// 归一化 locale 标签。
///
/// # 参数
/// - `raw`：原始 locale（如 `zh_CN.UTF-8`、`ja-JP`）
///
/// # 返回值
/// - `Option<String>`：归一化后的 `zh-CN` / `en` / `ja`；无法识别时 `None`
pub fn normalize_locale(raw: &str) -> Option<String> {
    let base = raw
        .split(['.', '@'])
        .next()
        .unwrap_or(raw)
        .trim()
        .replace('_', "-");
    if base.is_empty() || base.eq_ignore_ascii_case("C") || base.eq_ignore_ascii_case("POSIX") {
        return None;
    }
    let lower = base.to_ascii_lowercase();
    if lower == "en" || lower.starts_with("en-") {
        return Some("en".to_string());
    }
    if lower == "ja" || lower.starts_with("ja-") {
        return Some("ja".to_string());
    }
    if lower == "zh"
        || lower.starts_with("zh-cn")
        || lower.starts_with("zh-hans")
        || lower == "zh-sg"
    {
        return Some("zh-CN".to_string());
    }
    // 其他 zh-* 暂回退英文，避免误用简中资源
    if lower.starts_with("zh-") {
        return Some("en".to_string());
    }
    None
}

/// 按配置覆盖 → 环境变量 → 默认 `en` 解析 locale。
///
/// # 参数
/// - `config_locale`：`cli.locale` 配置
/// - `env_locale`：`LC_ALL` 或 `LANG`
///
/// # 返回值
/// - `Option<String>`：归一化 locale；两者皆无效时 `None`（调用方应默认 `en`）
pub fn resolve_locale(config_locale: Option<&str>, env_locale: Option<&str>) -> Option<String> {
    if let Some(raw) = config_locale.map(str::trim).filter(|s| !s.is_empty())
        && let Some(normalized) = normalize_locale(raw)
    {
        return Some(normalized);
    }
    if let Some(raw) = env_locale.map(str::trim).filter(|s| !s.is_empty()) {
        return normalize_locale(raw);
    }
    None
}
