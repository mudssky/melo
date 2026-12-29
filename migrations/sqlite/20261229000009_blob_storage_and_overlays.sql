-- 统一非音轨真源资产 Blob 存储索引（基于 Apache OpenDAL services-fs，内容寻址永不 LRU 淘汰）。
CREATE TABLE IF NOT EXISTS blobs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    sha256 TEXT NOT NULL UNIQUE,
    storage_key TEXT NOT NULL UNIQUE,
    kind TEXT NOT NULL,
    mime TEXT NOT NULL,
    size_bytes INTEGER NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_blobs_kind ON blobs(kind);

-- 只读曲库单曲覆写封面/歌词关联表（与音频文件隔离，解除只读后支持一键批量写回并释放覆盖层）。
CREATE TABLE IF NOT EXISTS song_asset_overlays (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    song_id INTEGER NOT NULL REFERENCES songs(id) ON DELETE CASCADE,
    asset_kind TEXT NOT NULL,
    blob_sha256 TEXT NOT NULL REFERENCES blobs(sha256),
    lyrics_format TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE(song_id, asset_kind)
);

CREATE INDEX IF NOT EXISTS idx_song_asset_overlays_blob ON song_asset_overlays(blob_sha256);

-- 歌单自定义封面 Blob 引用。
ALTER TABLE playlists ADD COLUMN cover_blob_sha256 TEXT;
CREATE INDEX IF NOT EXISTS idx_playlists_cover_blob ON playlists(cover_blob_sha256);
