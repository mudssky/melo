-- Melo v2.3 曲库根目录注册表（支持多目录、单目录只读保护与扫描历史摘要）

CREATE TABLE IF NOT EXISTS library_roots (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    path TEXT NOT NULL UNIQUE,
    name TEXT,
    read_only INTEGER NOT NULL DEFAULT 0,
    enabled INTEGER NOT NULL DEFAULT 1,
    from_config INTEGER NOT NULL DEFAULT 0,
    last_scanned_at TEXT,
    last_scan_duration_ms INTEGER,
    last_scan_added INTEGER NOT NULL DEFAULT 0,
    last_scan_updated INTEGER NOT NULL DEFAULT 0,
    last_scan_skipped INTEGER NOT NULL DEFAULT 0,
    last_scan_pruned INTEGER NOT NULL DEFAULT 0,
    last_scan_errors INTEGER NOT NULL DEFAULT 0,
    last_scan_error_summary TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_library_roots_enabled ON library_roots(enabled);
