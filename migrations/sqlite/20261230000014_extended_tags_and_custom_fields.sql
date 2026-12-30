-- 扩展标准音乐标签列、独立可搜索复用标签词典与自定义 KV 灵活字段

ALTER TABLE songs ADD COLUMN year INTEGER;
ALTER TABLE songs ADD COLUMN bpm INTEGER;
ALTER TABLE songs ADD COLUMN language TEXT;
ALTER TABLE songs ADD COLUMN grouping TEXT;
ALTER TABLE songs ADD COLUMN comment TEXT;
ALTER TABLE songs ADD COLUMN composer TEXT;
ALTER TABLE songs ADD COLUMN lyricist TEXT;
ALTER TABLE songs ADD COLUMN arranger TEXT;
ALTER TABLE songs ADD COLUMN compilation INTEGER NOT NULL DEFAULT 0;
ALTER TABLE songs ADD COLUMN musicbrainz_track_id TEXT;
ALTER TABLE songs ADD COLUMN isrc TEXT;

CREATE INDEX IF NOT EXISTS idx_songs_year ON songs(year);
CREATE INDEX IF NOT EXISTS idx_songs_bpm ON songs(bpm);
CREATE INDEX IF NOT EXISTS idx_songs_language ON songs(language);
CREATE INDEX IF NOT EXISTS idx_songs_grouping ON songs(grouping);

-- 独立可搜索复用的自定义标签词典（支持层级写法如 Vtuber/AZKi、语言/日语）
CREATE TABLE IF NOT EXISTS tags (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    normalized_name TEXT NOT NULL UNIQUE,
    color TEXT,
    description TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_tags_name ON tags(name);

-- 歌曲与自定义标签多对多关联表
CREATE TABLE IF NOT EXISTS song_tags (
    song_id INTEGER NOT NULL REFERENCES songs(id) ON DELETE CASCADE,
    tag_id INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
    created_at TEXT NOT NULL,
    PRIMARY KEY (song_id, tag_id)
);

CREATE INDEX IF NOT EXISTS idx_song_tags_tag_id ON song_tags(tag_id, song_id);

-- 歌曲自定义 KV 灵活字段（承接 vtubername、singername、llgroupname、data_source 等结构化属性）
CREATE TABLE IF NOT EXISTS song_custom_fields (
    song_id INTEGER NOT NULL REFERENCES songs(id) ON DELETE CASCADE,
    field_key TEXT NOT NULL,
    field_value TEXT NOT NULL,
    source TEXT NOT NULL DEFAULT 'manual',
    updated_at TEXT NOT NULL,
    PRIMARY KEY (song_id, field_key)
);

CREATE INDEX IF NOT EXISTS idx_song_custom_fields_kv ON song_custom_fields(field_key, field_value);
