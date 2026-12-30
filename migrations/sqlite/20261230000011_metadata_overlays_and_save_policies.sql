-- 单曲基础元数据本地覆盖层表（高性能不碰原文件、只读曲库安全回落、重扫自动保留、支持按需批量原子写回音频本体）。
CREATE TABLE IF NOT EXISTS song_metadata_overlays (
    song_id INTEGER PRIMARY KEY REFERENCES songs(id) ON DELETE CASCADE,
    title TEXT,
    artist TEXT,
    album TEXT,
    genre TEXT,
    track_no INTEGER,
    disc_no INTEGER,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

-- 歌曲信息编辑默认保存策略持久化表（单行配置，纯 SQLite 持久化，不受 read_only 限制；空字段回落至 config.toml）。
CREATE TABLE IF NOT EXISTS library_edit_preferences (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    metadata_save_strategy TEXT,
    cover_save_strategy TEXT,
    lyrics_save_strategy TEXT,
    updated_at TEXT NOT NULL
);
