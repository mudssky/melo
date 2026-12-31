use std::collections::BTreeMap;

use tempfile::tempdir;

use super::{PluginStore, redact_secrets, resolve_effective_config};
use crate::core::config::settings::Settings;
use crate::core::db::bootstrap::DatabaseBootstrap;
use crate::domain::plugin::manifest::{
    PluginCapability, PluginConfigField, PluginConfigFieldType, PluginConfigSelectOption,
    PluginManifest, PluginPermissions,
};

async fn test_store() -> (tempfile::TempDir, PluginStore) {
    let dir = tempdir().unwrap();
    let mut settings = Settings::default();
    settings.database.path =
        camino::Utf8PathBuf::from_path_buf(dir.path().join("melo.db")).unwrap();
    DatabaseBootstrap::new(&settings).init().await.unwrap();
    (dir, PluginStore::new(settings))
}

fn sample_manifest() -> PluginManifest {
    PluginManifest {
        id: "demo-scraper".to_string(),
        name: "Demo Scraper".to_string(),
        version: "1.0.0".to_string(),
        description: String::new(),
        author: String::new(),
        homepage: None,
        repository: None,
        min_melo_version: None,
        entry: "index.js".to_string(),
        capabilities: vec![PluginCapability::Metadata, PluginCapability::Lyrics],
        permissions: PluginPermissions::default(),
        config_schema: vec![
            PluginConfigField {
                key: "cookie".to_string(),
                label: "Cookie".to_string(),
                field_type: PluginConfigFieldType::Secret,
                required: false,
                description: String::new(),
                default: None,
                options: vec![],
            },
            PluginConfigField {
                key: "region".to_string(),
                label: "Region".to_string(),
                field_type: PluginConfigFieldType::Select,
                required: false,
                description: String::new(),
                default: Some(serde_json::json!("cn")),
                options: vec![
                    PluginConfigSelectOption {
                        value: "cn".to_string(),
                        label: "CN".to_string(),
                    },
                    PluginConfigSelectOption {
                        value: "global".to_string(),
                        label: "Global".to_string(),
                    },
                ],
            },
            PluginConfigField {
                key: "prefer_verbatim".to_string(),
                label: "Verbatim".to_string(),
                field_type: PluginConfigFieldType::Boolean,
                required: false,
                description: String::new(),
                default: Some(serde_json::json!(true)),
                options: vec![],
            },
        ],
        cache: Default::default(),
    }
}

#[tokio::test]
async fn state_upsert_preserves_and_masks_secret() {
    let (_dir, store) = test_store().await;
    let manifest = sample_manifest();

    let mut patch = BTreeMap::new();
    patch.insert(
        "cookie".to_string(),
        serde_json::json!("MUSIC_U=topsecret123"),
    );
    patch.insert("region".to_string(), serde_json::json!("global"));

    let saved = store
        .upsert_state(&manifest, Some(false), Some(20), Some(&patch))
        .await
        .unwrap();
    assert!(!saved.enabled);
    assert_eq!(saved.priority, 20);

    let effective = resolve_effective_config(&manifest, Some(&saved));
    assert_eq!(
        effective.runtime_values.get("cookie"),
        Some(&serde_json::json!("MUSIC_U=topsecret123"))
    );
    assert_eq!(
        effective.masked_values.get("cookie"),
        Some(&serde_json::json!(""))
    );
    assert_eq!(effective.configured_secret_keys, vec!["cookie"]);
    assert_eq!(
        redact_secrets(
            "sending MUSIC_U=topsecret123 ok",
            &effective.secret_values_for_redaction
        ),
        "sending [REDACTED] ok"
    );

    // 传入 null 时保留原有密钥
    let mut keep_patch = BTreeMap::new();
    keep_patch.insert("cookie".to_string(), serde_json::Value::Null);
    let kept = store
        .upsert_state(&manifest, Some(true), None, Some(&keep_patch))
        .await
        .unwrap();
    assert!(kept.enabled);
    assert_eq!(
        kept.config.get("cookie"),
        Some(&serde_json::json!("MUSIC_U=topsecret123"))
    );

    // 传入空串时显式清空密钥
    let mut clear_patch = BTreeMap::new();
    clear_patch.insert("cookie".to_string(), serde_json::json!(""));
    let cleared = store
        .upsert_state(&manifest, None, None, Some(&clear_patch))
        .await
        .unwrap();
    assert!(!cleared.config.contains_key("cookie"));
}

#[tokio::test]
async fn kv_cache_supports_isolation_ttl_and_delete() {
    let (_dir, store) = test_store().await;
    store
        .cache_set("plugin-a", "token", "abc", Some(300))
        .await
        .unwrap();
    store
        .cache_set("plugin-b", "token", "xyz", Some(300))
        .await
        .unwrap();

    assert_eq!(
        store
            .cache_get("plugin-a", "token")
            .await
            .unwrap()
            .as_deref(),
        Some("abc")
    );
    assert_eq!(
        store
            .cache_get("plugin-b", "token")
            .await
            .unwrap()
            .as_deref(),
        Some("xyz")
    );

    store.cache_delete("plugin-a", "token").await.unwrap();
    assert!(
        store
            .cache_get("plugin-a", "token")
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        store
            .cache_get("plugin-b", "token")
            .await
            .unwrap()
            .as_deref(),
        Some("xyz")
    );
}
