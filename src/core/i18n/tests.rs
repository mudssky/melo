use super::{catalog_for, normalize_locale, resolve_locale};

#[test]
fn normalize_locale_maps_common_variants() {
    assert_eq!(normalize_locale("zh_CN.UTF-8").as_deref(), Some("zh-CN"));
    assert_eq!(normalize_locale("zh-Hans").as_deref(), Some("zh-CN"));
    assert_eq!(normalize_locale("en_US").as_deref(), Some("en"));
    assert_eq!(normalize_locale("ja_JP.UTF-8").as_deref(), Some("ja"));
    assert_eq!(normalize_locale("C").as_deref(), None);
}

#[test]
fn resolve_locale_prefers_config_over_env() {
    assert_eq!(
        resolve_locale(Some("ja"), Some("zh_CN.UTF-8")).as_deref(),
        Some("ja")
    );
    assert_eq!(
        resolve_locale(None, Some("zh_CN.UTF-8")).as_deref(),
        Some("zh-CN")
    );
    assert_eq!(resolve_locale(None, None), None);
}

#[test]
fn catalog_falls_back_to_english_for_missing_keys() {
    let catalog = catalog_for("ja");
    // ja 包应包含主 about；缺失 key 时回退 en 或 key
    assert!(!catalog.t("cli.about").is_empty());
    assert_eq!(
        catalog.t("definitely.missing.key"),
        "definitely.missing.key"
    );
}
