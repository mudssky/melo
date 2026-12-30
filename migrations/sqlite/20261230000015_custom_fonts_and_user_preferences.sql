-- 用户上传或按需拉取的歌词自定义字体元数据（真实字节内容寻址存放在 blobs 表 kind='custom_font'）。
CREATE TABLE IF NOT EXISTS custom_fonts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    family TEXT NOT NULL,
    format TEXT NOT NULL,
    source TEXT NOT NULL DEFAULT 'upload',
    catalog_key TEXT,
    blob_sha256 TEXT NOT NULL REFERENCES blobs(sha256),
    size_bytes INTEGER NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_custom_fonts_blob ON custom_fonts(blob_sha256);
CREATE UNIQUE INDEX IF NOT EXISTS idx_custom_fonts_catalog_key
    ON custom_fonts(catalog_key)
    WHERE catalog_key IS NOT NULL;

-- 通用跨端用户偏好 JSON 存储（按命名空间隔离，如 player_skin）。
CREATE TABLE IF NOT EXISTS user_preferences (
    namespace TEXT PRIMARY KEY,
    payload_json TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
