-- 插件运行态（启停开关、聚合优先级、表单配置）与按插件隔离的持久化 KV 缓存
CREATE TABLE IF NOT EXISTS plugin_states (
    plugin_id TEXT PRIMARY KEY NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 1,
    priority INTEGER NOT NULL DEFAULT 100,
    config_json TEXT NOT NULL DEFAULT '{}',
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_plugin_states_priority
    ON plugin_states(priority ASC, plugin_id ASC);

CREATE TABLE IF NOT EXISTS plugin_kv_cache (
    plugin_id TEXT NOT NULL,
    cache_key TEXT NOT NULL,
    cache_value TEXT NOT NULL,
    expires_at INTEGER,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (plugin_id, cache_key)
);

CREATE INDEX IF NOT EXISTS idx_plugin_kv_cache_expires
    ON plugin_kv_cache(expires_at);
