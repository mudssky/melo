//! 插件运行态（启停、优先级、声明式表单配置）与按插件隔离的 SQLite KV 持久化缓存。
//!
//! 设计要点：
//! - `plugin_states` 表保存 `enabled` / `priority` / `config_json`，默认启用且优先级为 `100`
//! - `secret` 字段在 API 返回时脱敏（仅返回 `secret_keys_configured` 标记），且未传或传 `null` 时保留原值、传空串清空
//! - `plugin_kv_cache` 严格限制单值 64 KiB 与单插件 256 个 key，写入前清理过期项

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use sqlx::Row;

use super::error::{PluginError, PluginResult};
use super::manifest::{PluginConfigFieldType, PluginManifest};
use crate::core::config::settings::Settings;
use crate::core::db::connection::connect;

/// 默认插件聚合优先级（数值越小越靠前）。
pub const DEFAULT_PLUGIN_PRIORITY: i32 = 100;
/// 单个 KV 缓存值的最大字节数（64 KiB）。
pub const MAX_KV_VALUE_BYTES: usize = 64 * 1024;
/// 单个 KV 缓存键的最大字节数。
pub const MAX_KV_KEY_BYTES: usize = 128;
/// 单个插件允许持有的最大 KV 缓存条目数。
pub const MAX_KV_ENTRIES_PER_PLUGIN: i64 = 256;

/// SQLite 持久化的单插件运行态记录。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginPersistedState {
    /// 插件 ID。
    pub plugin_id: String,
    /// 是否启用。
    pub enabled: bool,
    /// 聚合优先级（越小越优先）。
    pub priority: i32,
    /// 已保存的原始配置键值映射（含 secret 真实值，仅宿主机内部持有）。
    pub config: BTreeMap<String, serde_json::Value>,
    /// 最近更新时间（RFC3339）。
    pub updated_at: String,
}

/// 面向沙盒注入与 API 展示的插件有效配置视图。
#[derive(Debug, Clone, Default)]
pub struct EffectivePluginConfig {
    /// 注入沙盒 `melo.config` 的完整配置（已合并 schema 默认值，含真实 secret）。
    pub runtime_values: BTreeMap<String, serde_json::Value>,
    /// 面向 API/前端展示的脱敏配置（`secret` 字段值统一清空，不暴露明文）。
    pub masked_values: BTreeMap<String, serde_json::Value>,
    /// 已经配置了非空值的 `secret` 字段键名列表（供前端渲染「已设置」占位符）。
    pub configured_secret_keys: Vec<String>,
    /// 用于对 `melo.log` 进行实时打码的非空敏感值列表。
    pub secret_values_for_redaction: Vec<String>,
}

/// 插件状态与 KV 缓存 SQLite 仓储。
#[derive(Clone)]
pub struct PluginStore {
    settings: Settings,
}

impl PluginStore {
    /// 基于全局配置构造插件 SQLite 仓储。
    ///
    /// # 参数
    /// - `settings`：全局配置
    ///
    /// # 返回值
    /// - `Self`：仓储实例
    pub fn new(settings: Settings) -> Self {
        Self { settings }
    }

    /// 一次性读取全部已持久化的插件运行态。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `PluginResult<HashMap<String, PluginPersistedState>>`：按 `plugin_id` 索引的状态表
    pub async fn load_all_states(&self) -> PluginResult<HashMap<String, PluginPersistedState>> {
        let pool = connect(&self.settings)
            .await
            .map_err(|err| PluginError::Io(format!("plugin_store_connect_failed: {err}")))?;
        let rows = sqlx::query(
            "SELECT plugin_id, enabled, priority, config_json, updated_at FROM plugin_states",
        )
        .fetch_all(&pool)
        .await
        .map_err(|err| PluginError::Io(format!("load_plugin_states_failed: {err}")))?;

        let mut out = HashMap::with_capacity(rows.len());
        for row in rows {
            let plugin_id: String = row
                .try_get("plugin_id")
                .map_err(|err| PluginError::Io(err.to_string()))?;
            let enabled: i64 = row
                .try_get("enabled")
                .map_err(|err| PluginError::Io(err.to_string()))?;
            let priority: i64 = row
                .try_get("priority")
                .map_err(|err| PluginError::Io(err.to_string()))?;
            let config_json: String = row
                .try_get("config_json")
                .map_err(|err| PluginError::Io(err.to_string()))?;
            let updated_at: String = row
                .try_get("updated_at")
                .map_err(|err| PluginError::Io(err.to_string()))?;
            let config = serde_json::from_str::<BTreeMap<String, serde_json::Value>>(&config_json)
                .unwrap_or_default();
            out.insert(
                plugin_id.clone(),
                PluginPersistedState {
                    plugin_id,
                    enabled: enabled != 0,
                    priority: i32::try_from(priority).unwrap_or(DEFAULT_PLUGIN_PRIORITY),
                    config,
                    updated_at,
                },
            );
        }
        Ok(out)
    }

    /// 读取单个插件的持久化运行态。
    ///
    /// # 参数
    /// - `plugin_id`：插件 ID
    ///
    /// # 返回值
    /// - `PluginResult<Option<PluginPersistedState>>`：存在则返回记录
    pub async fn load_state(&self, plugin_id: &str) -> PluginResult<Option<PluginPersistedState>> {
        let pool = connect(&self.settings)
            .await
            .map_err(|err| PluginError::Io(format!("plugin_store_connect_failed: {err}")))?;
        let row = sqlx::query(
            "SELECT plugin_id, enabled, priority, config_json, updated_at
             FROM plugin_states WHERE plugin_id = ?",
        )
        .bind(plugin_id)
        .fetch_optional(&pool)
        .await
        .map_err(|err| PluginError::Io(format!("load_plugin_state_failed: {err}")))?;

        let Some(row) = row else {
            return Ok(None);
        };
        let enabled: i64 = row
            .try_get("enabled")
            .map_err(|err| PluginError::Io(err.to_string()))?;
        let priority: i64 = row
            .try_get("priority")
            .map_err(|err| PluginError::Io(err.to_string()))?;
        let config_json: String = row
            .try_get("config_json")
            .map_err(|err| PluginError::Io(err.to_string()))?;
        let updated_at: String = row
            .try_get("updated_at")
            .map_err(|err| PluginError::Io(err.to_string()))?;
        let config = serde_json::from_str::<BTreeMap<String, serde_json::Value>>(&config_json)
            .unwrap_or_default();
        Ok(Some(PluginPersistedState {
            plugin_id: plugin_id.to_string(),
            enabled: enabled != 0,
            priority: i32::try_from(priority).unwrap_or(DEFAULT_PLUGIN_PRIORITY),
            config,
            updated_at,
        }))
    }

    /// 原子更新插件启停开关、聚合优先级与声明式配置表单。
    ///
    /// 安全约定：
    /// - 仅接受 `manifest.config_schema` 已声明的键名
    /// - 对 `secret` 字段：补丁中未包含该键或值为 `null` 时保留原有密钥；传入空字符串 `""` 时显式清空；传入非空字符串时覆盖
    ///
    /// # 参数
    /// - `manifest`：目标插件清单
    /// - `enabled`：可选启停状态更新
    /// - `priority`：可选优先级更新
    /// - `config_patch`：可选配置项补丁
    ///
    /// # 返回值
    /// - `PluginResult<PluginPersistedState>`：更新后的完整持久化状态
    pub async fn upsert_state(
        &self,
        manifest: &PluginManifest,
        enabled: Option<bool>,
        priority: Option<i32>,
        config_patch: Option<&BTreeMap<String, serde_json::Value>>,
    ) -> PluginResult<PluginPersistedState> {
        let existing = self.load_state(&manifest.id).await?;
        let next_enabled = enabled.unwrap_or_else(|| existing.as_ref().is_none_or(|s| s.enabled));
        let next_priority = priority
            .unwrap_or_else(|| {
                existing
                    .as_ref()
                    .map_or(DEFAULT_PLUGIN_PRIORITY, |s| s.priority)
            })
            .clamp(-10_000, 10_000);
        let mut next_config = existing.map(|s| s.config).unwrap_or_default();

        if let Some(patch) = config_patch {
            let schema_map: HashMap<&str, _> = manifest
                .config_schema
                .iter()
                .map(|field| (field.key.as_str(), field))
                .collect();

            for (key, value) in patch {
                let Some(field) = schema_map.get(key.as_str()) else {
                    return Err(PluginError::Contract(format!(
                        "unknown config key `{key}` for plugin `{}`",
                        manifest.id
                    )));
                };
                match field.field_type {
                    PluginConfigFieldType::Secret => {
                        if value.is_null() {
                            // `null` 表示前端未改动已保存的密钥，保留原值
                            continue;
                        }
                        let Some(text) = value.as_str() else {
                            return Err(PluginError::Contract(format!(
                                "secret config `{key}` must be a string"
                            )));
                        };
                        if text.is_empty() {
                            next_config.remove(key);
                        } else {
                            next_config
                                .insert(key.clone(), serde_json::Value::String(text.to_string()));
                        }
                    }
                    PluginConfigFieldType::Boolean => {
                        if value.is_null() {
                            next_config.remove(key);
                        } else if let Some(flag) = value.as_bool() {
                            next_config.insert(key.clone(), serde_json::Value::Bool(flag));
                        } else {
                            return Err(PluginError::Contract(format!(
                                "boolean config `{key}` must be true or false"
                            )));
                        }
                    }
                    PluginConfigFieldType::Select => {
                        if value.is_null() {
                            next_config.remove(key);
                        } else if let Some(text) = value.as_str() {
                            if !text.is_empty()
                                && !field.options.iter().any(|opt| opt.value == text)
                            {
                                return Err(PluginError::Contract(format!(
                                    "invalid select option `{text}` for config `{key}`"
                                )));
                            }
                            if text.is_empty() {
                                next_config.remove(key);
                            } else {
                                next_config.insert(
                                    key.clone(),
                                    serde_json::Value::String(text.to_string()),
                                );
                            }
                        } else {
                            return Err(PluginError::Contract(format!(
                                "select config `{key}` must be a string"
                            )));
                        }
                    }
                    PluginConfigFieldType::Text => {
                        if value.is_null() {
                            next_config.remove(key);
                        } else if let Some(text) = value.as_str() {
                            if text.is_empty() {
                                next_config.remove(key);
                            } else {
                                next_config.insert(
                                    key.clone(),
                                    serde_json::Value::String(text.to_string()),
                                );
                            }
                        } else {
                            return Err(PluginError::Contract(format!(
                                "text config `{key}` must be a string"
                            )));
                        }
                    }
                }
            }
        }

        let updated_at = now_rfc3339();
        let config_json = serde_json::to_string(&next_config)?;
        let pool = connect(&self.settings)
            .await
            .map_err(|err| PluginError::Io(format!("plugin_store_connect_failed: {err}")))?;
        sqlx::query(
            "INSERT INTO plugin_states (plugin_id, enabled, priority, config_json, updated_at)
             VALUES (?, ?, ?, ?, ?)
             ON CONFLICT(plugin_id) DO UPDATE SET
               enabled = excluded.enabled,
               priority = excluded.priority,
               config_json = excluded.config_json,
               updated_at = excluded.updated_at",
        )
        .bind(&manifest.id)
        .bind(if next_enabled { 1_i64 } else { 0_i64 })
        .bind(i64::from(next_priority))
        .bind(&config_json)
        .bind(&updated_at)
        .execute(&pool)
        .await
        .map_err(|err| PluginError::Io(format!("upsert_plugin_state_failed: {err}")))?;

        Ok(PluginPersistedState {
            plugin_id: manifest.id.clone(),
            enabled: next_enabled,
            priority: next_priority,
            config: next_config,
            updated_at,
        })
    }

    /// 卸载插件时同步清理其持久化状态与全部 KV 缓存条目。
    ///
    /// # 参数
    /// - `plugin_id`：被卸载的插件 ID
    ///
    /// # 返回值
    /// - `PluginResult<()>`：清理结果
    pub async fn delete_plugin_data(&self, plugin_id: &str) -> PluginResult<()> {
        let pool = connect(&self.settings)
            .await
            .map_err(|err| PluginError::Io(format!("plugin_store_connect_failed: {err}")))?;
        sqlx::query("DELETE FROM plugin_states WHERE plugin_id = ?")
            .bind(plugin_id)
            .execute(&pool)
            .await
            .map_err(|err| PluginError::Io(format!("delete_plugin_state_failed: {err}")))?;
        sqlx::query("DELETE FROM plugin_kv_cache WHERE plugin_id = ?")
            .bind(plugin_id)
            .execute(&pool)
            .await
            .map_err(|err| PluginError::Io(format!("delete_plugin_cache_failed: {err}")))?;
        Ok(())
    }

    /// 读取插件隔离 KV 缓存（自动忽略并清理过期条目）。
    ///
    /// # 参数
    /// - `plugin_id`：插件 ID
    /// - `key`：缓存键名
    ///
    /// # 返回值
    /// - `PluginResult<Option<String>>`：命中且未过期返回缓存值
    pub async fn cache_get(&self, plugin_id: &str, key: &str) -> PluginResult<Option<String>> {
        validate_cache_key(key)?;
        let pool = connect(&self.settings)
            .await
            .map_err(|err| PluginError::Io(format!("plugin_cache_connect_failed: {err}")))?;
        let now = now_unix_secs();
        let row = sqlx::query(
            "SELECT cache_value, expires_at FROM plugin_kv_cache
             WHERE plugin_id = ? AND cache_key = ?",
        )
        .bind(plugin_id)
        .bind(key)
        .fetch_optional(&pool)
        .await
        .map_err(|err| PluginError::Io(format!("plugin_cache_get_failed: {err}")))?;

        let Some(row) = row else {
            return Ok(None);
        };
        let expires_at: Option<i64> = row
            .try_get("expires_at")
            .map_err(|err| PluginError::Io(err.to_string()))?;
        if let Some(exp) = expires_at
            && exp <= now
        {
            let _ =
                sqlx::query("DELETE FROM plugin_kv_cache WHERE plugin_id = ? AND cache_key = ?")
                    .bind(plugin_id)
                    .bind(key)
                    .execute(&pool)
                    .await;
            return Ok(None);
        }
        let value: String = row
            .try_get("cache_value")
            .map_err(|err| PluginError::Io(err.to_string()))?;
        Ok(Some(value))
    }

    /// 写入宿主机托管的插件响应缓存（例如发现页榜单/歌单结果，上限 512 KiB，随插件卸载一并清理）。
    ///
    /// # 参数
    /// - `plugin_id`：插件 ID
    /// - `key`：缓存键名（建议带 `__host:` 前缀避免与插件 JS 键冲突）
    /// - `value`：序列化后的 JSON 响应
    /// - `ttl_seconds`：过期秒数（`<= 0` 时等价删除）
    ///
    /// # 返回值
    /// - `PluginResult<()>`：写入结果
    pub async fn host_cache_set(
        &self,
        plugin_id: &str,
        key: &str,
        value: &str,
        ttl_seconds: i64,
    ) -> PluginResult<()> {
        const MAX_HOST_CACHE_BYTES: usize = 512 * 1024;
        validate_cache_key(key)?;
        if ttl_seconds <= 0 {
            return self.cache_delete(plugin_id, key).await;
        }
        if value.len() > MAX_HOST_CACHE_BYTES {
            return Ok(());
        }
        let pool = connect(&self.settings)
            .await
            .map_err(|err| PluginError::Io(format!("plugin_cache_connect_failed: {err}")))?;
        let now = now_unix_secs();
        let expires_at = now.saturating_add(ttl_seconds);
        let updated_at = now_rfc3339();
        sqlx::query(
            "INSERT INTO plugin_kv_cache (plugin_id, cache_key, cache_value, expires_at, updated_at)
             VALUES (?, ?, ?, ?, ?)
             ON CONFLICT(plugin_id, cache_key) DO UPDATE SET
               cache_value = excluded.cache_value,
               expires_at = excluded.expires_at,
               updated_at = excluded.updated_at",
        )
        .bind(plugin_id)
        .bind(key)
        .bind(value)
        .bind(expires_at)
        .bind(&updated_at)
        .execute(&pool)
        .await
        .map_err(|err| PluginError::Io(format!("plugin_host_cache_set_failed: {err}")))?;
        Ok(())
    }

    /// 写入插件隔离 KV 缓存（强制单值 64 KiB 与单插件 256 键上限）。
    ///
    /// # 参数
    /// - `plugin_id`：插件 ID
    /// - `key`：缓存键名
    /// - `value`：缓存字符串值
    /// - `ttl_seconds`：可选过期秒数（`None` 表示不过期；`<= 0` 等价删除）
    ///
    /// # 返回值
    /// - `PluginResult<()>`：写入结果
    pub async fn cache_set(
        &self,
        plugin_id: &str,
        key: &str,
        value: &str,
        ttl_seconds: Option<i64>,
    ) -> PluginResult<()> {
        validate_cache_key(key)?;
        if value.len() > MAX_KV_VALUE_BYTES {
            return Err(PluginError::Execution(format!(
                "plugin cache value exceeds limit {MAX_KV_VALUE_BYTES} bytes"
            )));
        }
        if let Some(ttl) = ttl_seconds
            && ttl <= 0
        {
            return self.cache_delete(plugin_id, key).await;
        }
        let pool = connect(&self.settings)
            .await
            .map_err(|err| PluginError::Io(format!("plugin_cache_connect_failed: {err}")))?;
        let now = now_unix_secs();
        let expires_at = ttl_seconds.map(|ttl| now.saturating_add(ttl));

        // 顺手清理当前插件已过期条目，避免僵尸键占满配额
        let _ = sqlx::query(
            "DELETE FROM plugin_kv_cache
             WHERE plugin_id = ? AND expires_at IS NOT NULL AND expires_at <= ?",
        )
        .bind(plugin_id)
        .bind(now)
        .execute(&pool)
        .await;

        let count_row = sqlx::query(
            "SELECT COUNT(*) AS cnt,
                    SUM(CASE WHEN cache_key = ? THEN 1 ELSE 0 END) AS has_key
             FROM plugin_kv_cache WHERE plugin_id = ?",
        )
        .bind(key)
        .bind(plugin_id)
        .fetch_one(&pool)
        .await
        .map_err(|err| PluginError::Io(format!("plugin_cache_count_failed: {err}")))?;
        let count: i64 = count_row
            .try_get("cnt")
            .map_err(|err| PluginError::Io(err.to_string()))?;
        let has_key: i64 = count_row
            .try_get::<Option<i64>, _>("has_key")
            .map_err(|err| PluginError::Io(err.to_string()))?
            .unwrap_or(0);
        if has_key == 0 && count >= MAX_KV_ENTRIES_PER_PLUGIN {
            return Err(PluginError::Execution(format!(
                "plugin `{plugin_id}` exceeded cache key limit ({MAX_KV_ENTRIES_PER_PLUGIN})"
            )));
        }

        let updated_at = now_rfc3339();
        sqlx::query(
            "INSERT INTO plugin_kv_cache (plugin_id, cache_key, cache_value, expires_at, updated_at)
             VALUES (?, ?, ?, ?, ?)
             ON CONFLICT(plugin_id, cache_key) DO UPDATE SET
               cache_value = excluded.cache_value,
               expires_at = excluded.expires_at,
               updated_at = excluded.updated_at",
        )
        .bind(plugin_id)
        .bind(key)
        .bind(value)
        .bind(expires_at)
        .bind(&updated_at)
        .execute(&pool)
        .await
        .map_err(|err| PluginError::Io(format!("plugin_cache_set_failed: {err}")))?;
        Ok(())
    }

    /// 删除插件隔离 KV 缓存中的指定键。
    ///
    /// # 参数
    /// - `plugin_id`：插件 ID
    /// - `key`：缓存键名
    ///
    /// # 返回值
    /// - `PluginResult<()>`：删除结果
    pub async fn cache_delete(&self, plugin_id: &str, key: &str) -> PluginResult<()> {
        validate_cache_key(key)?;
        let pool = connect(&self.settings)
            .await
            .map_err(|err| PluginError::Io(format!("plugin_cache_connect_failed: {err}")))?;
        sqlx::query("DELETE FROM plugin_kv_cache WHERE plugin_id = ? AND cache_key = ?")
            .bind(plugin_id)
            .bind(key)
            .execute(&pool)
            .await
            .map_err(|err| PluginError::Io(format!("plugin_cache_delete_failed: {err}")))?;
        Ok(())
    }
}

/// 合并插件清单默认值与持久化用户配置，同时构建脱敏 API 视图与日志打码清单。
///
/// # 参数
/// - `manifest`：插件清单
/// - `persisted`：可选持久化状态
///
/// # 返回值
/// - `EffectivePluginConfig`：运行期注入配置、API 脱敏配置与敏感词列表
pub fn resolve_effective_config(
    manifest: &PluginManifest,
    persisted: Option<&PluginPersistedState>,
) -> EffectivePluginConfig {
    let mut out = EffectivePluginConfig::default();
    for field in &manifest.config_schema {
        let stored = persisted.and_then(|s| s.config.get(&field.key)).cloned();
        let effective = stored.or_else(|| field.default.clone());
        match field.field_type {
            PluginConfigFieldType::Secret => {
                if let Some(val) = effective {
                    let non_empty_secret = val
                        .as_str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                    if let Some(secret) = non_empty_secret {
                        out.configured_secret_keys.push(field.key.clone());
                        if secret.len() >= 4 {
                            out.secret_values_for_redaction.push(secret.clone());
                        }
                        out.runtime_values
                            .insert(field.key.clone(), serde_json::Value::String(secret));
                    }
                }
                // API 返回永不携带 secret 明文，统一返回空串占位
                out.masked_values
                    .insert(field.key.clone(), serde_json::Value::String(String::new()));
            }
            _ => {
                if let Some(val) = effective {
                    out.runtime_values.insert(field.key.clone(), val.clone());
                    out.masked_values.insert(field.key.clone(), val);
                }
            }
        }
    }
    out
}

/// 对日志文本中的敏感配置值执行实时脱敏。
///
/// # 参数
/// - `message`：插件原始日志消息
/// - `secrets`：当前插件的非空敏感配置值列表
///
/// # 返回值
/// - `String`：脱敏后的安全日志文本
pub fn redact_secrets(message: &str, secrets: &[String]) -> String {
    let mut sanitized = message.to_string();
    for secret in secrets {
        if !secret.is_empty() && sanitized.contains(secret.as_str()) {
            sanitized = sanitized.replace(secret.as_str(), "[REDACTED]");
        }
    }
    sanitized
}

fn validate_cache_key(key: &str) -> PluginResult<()> {
    let trimmed = key.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_KV_KEY_BYTES {
        return Err(PluginError::Execution(format!(
            "plugin cache key must be 1..={MAX_KV_KEY_BYTES} bytes"
        )));
    }
    Ok(())
}

fn now_unix_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn now_rfc3339() -> String {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_string())
}

#[cfg(test)]
mod tests;
