-- 本地离线声学识曲 Landmark 星座图索引（严格仅存本地 SQLite，绝不写回原音频文件）
CREATE TABLE IF NOT EXISTS song_landmarks (
    song_id INTEGER PRIMARY KEY REFERENCES songs(id) ON DELETE CASCADE,
    landmark_blob BLOB NOT NULL,
    landmark_count INTEGER NOT NULL DEFAULT 0,
    duration_seconds REAL,
    algorithm_version INTEGER NOT NULL DEFAULT 1,
    file_mtime INTEGER NOT NULL DEFAULT 0,
    file_size INTEGER NOT NULL DEFAULT 0,
    computed_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_song_landmarks_algo_mtime
    ON song_landmarks(algorithm_version, file_mtime);

-- 歌词纯文本清洗列：剥离 LRC 时间标签、元信息头与 TTML 标签，避免污染 FTS5 检索或截断中文子串；
-- 保留 songs.lyrics 原文用于播放页时间轴展示与导出保真。
ALTER TABLE songs ADD COLUMN lyrics_plain TEXT;

-- 重建 songs_fts 为独立 trigram FTS5 表，通过触发器索引清洗后的 lyrics_plain（未清洗时回落 lyrics），
-- 保持列名 (title, lyrics, genre) 不变以完全兼容既有检索 SQL。
DROP TRIGGER IF EXISTS songs_fts_ai;
DROP TRIGGER IF EXISTS songs_fts_ad;
DROP TRIGGER IF EXISTS songs_fts_au;
DROP TABLE IF EXISTS songs_fts;

CREATE VIRTUAL TABLE songs_fts USING fts5(
    title, lyrics, genre, tokenize='trigram'
);

INSERT INTO songs_fts(rowid, title, lyrics, genre)
SELECT
    id,
    title,
    COALESCE(NULLIF(lyrics_plain, ''), lyrics, ''),
    COALESCE(genre, '')
FROM songs;

CREATE TRIGGER songs_fts_ai AFTER INSERT ON songs BEGIN
    INSERT INTO songs_fts(rowid, title, lyrics, genre)
    VALUES (
        new.id,
        new.title,
        COALESCE(NULLIF(new.lyrics_plain, ''), new.lyrics, ''),
        COALESCE(new.genre, '')
    );
END;

CREATE TRIGGER songs_fts_ad AFTER DELETE ON songs BEGIN
    DELETE FROM songs_fts WHERE rowid = old.id;
END;

CREATE TRIGGER songs_fts_au AFTER UPDATE OF title, lyrics, lyrics_plain, genre ON songs BEGIN
    DELETE FROM songs_fts WHERE rowid = old.id;
    INSERT INTO songs_fts(rowid, title, lyrics, genre)
    VALUES (
        new.id,
        new.title,
        COALESCE(NULLIF(new.lyrics_plain, ''), new.lyrics, ''),
        COALESCE(new.genre, '')
    );
END;
