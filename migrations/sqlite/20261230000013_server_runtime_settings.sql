-- 服务端运行态配置表（单行记录，支持在 Web/CLI 在线修改并重启持久化；NULL 字段自动回落至 config.toml / 环境变量默认值）
CREATE TABLE IF NOT EXISTS server_runtime_settings (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    default_read_only INTEGER,
    scan_on_startup INTEGER,
    scan_interval_minutes INTEGER,
    scan_concurrency INTEGER,
    sidecar_priority TEXT,
    updated_at TEXT NOT NULL
);
