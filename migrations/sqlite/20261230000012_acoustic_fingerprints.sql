-- 声学指纹索引与跨格式查重忽略记录（严守只读保护：所有计算出的声学指纹默认仅写入 SQLite）

CREATE TABLE IF NOT EXISTS song_fingerprints (
    song_id INTEGER PRIMARY KEY REFERENCES songs(id) ON DELETE CASCADE,
    acoustid_id TEXT,
    fingerprint_text TEXT,
    fingerprint_raw BLOB,
    fingerprint_duration REAL,
    algorithm_version INTEGER NOT NULL DEFAULT 2,
    source TEXT NOT NULL DEFAULT 'computed',
    file_mtime INTEGER NOT NULL DEFAULT 0,
    file_size INTEGER NOT NULL DEFAULT 0,
    computed_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_song_fingerprints_acoustid_id
    ON song_fingerprints(acoustid_id)
    WHERE acoustid_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS idx_song_fingerprints_source
    ON song_fingerprints(source);

CREATE TABLE IF NOT EXISTS duplicate_dismissals (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    song_id_a INTEGER NOT NULL REFERENCES songs(id) ON DELETE CASCADE,
    song_id_b INTEGER NOT NULL REFERENCES songs(id) ON DELETE CASCADE,
    reason TEXT,
    created_at TEXT NOT NULL,
    UNIQUE(song_id_a, song_id_b),
    CHECK(song_id_a < song_id_b)
);

CREATE INDEX IF NOT EXISTS idx_duplicate_dismissals_song_b
    ON duplicate_dismissals(song_id_b);
