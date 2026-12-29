-- Melo v2 初始 SQLite Schema（单一真源：音频文件内嵌标签，数据库作为高速索引、歌单与会话状态层）

CREATE TABLE IF NOT EXISTS artists (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE,
    sort_name TEXT,
    search_name TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS albums (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    title TEXT NOT NULL,
    album_artist_id INTEGER REFERENCES artists(id) ON DELETE SET NULL,
    year INTEGER,
    source_dir TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_albums_title ON albums(title);

CREATE TABLE IF NOT EXISTS songs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    path TEXT NOT NULL UNIQUE,
    title TEXT NOT NULL,
    artist_id INTEGER REFERENCES artists(id) ON DELETE SET NULL,
    album_id INTEGER REFERENCES albums(id) ON DELETE SET NULL,
    track_no INTEGER,
    disc_no INTEGER,
    duration_seconds REAL,
    genre TEXT,
    lyrics TEXT,
    lyrics_source_kind TEXT NOT NULL DEFAULT 'none',
    lyrics_source_path TEXT,
    lyrics_format TEXT,
    lyrics_updated_at TEXT,
    timed_lines_json TEXT,
    format TEXT,
    bitrate INTEGER,
    sample_rate INTEGER,
    bit_depth INTEGER,
    channels INTEGER,
    file_size INTEGER NOT NULL DEFAULT 0,
    file_mtime INTEGER NOT NULL DEFAULT 0,
    added_at TEXT NOT NULL,
    scanned_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_songs_artist_id ON songs(artist_id);
CREATE INDEX IF NOT EXISTS idx_songs_album_id ON songs(album_id);
CREATE INDEX IF NOT EXISTS idx_songs_title ON songs(title);

-- FTS5 全文检索索引（标题 + 歌词 + 流派）
CREATE VIRTUAL TABLE IF NOT EXISTS songs_fts USING fts5(
    title,
    lyrics,
    genre,
    content='songs',
    content_rowid='id',
    tokenize='unicode61'
);

CREATE TRIGGER IF NOT EXISTS songs_fts_ai AFTER INSERT ON songs BEGIN
    INSERT INTO songs_fts(rowid, title, lyrics, genre)
    VALUES (new.id, new.title, COALESCE(new.lyrics, ''), COALESCE(new.genre, ''));
END;

CREATE TRIGGER IF NOT EXISTS songs_fts_ad AFTER DELETE ON songs BEGIN
    INSERT INTO songs_fts(songs_fts, rowid, title, lyrics, genre)
    VALUES ('delete', old.id, old.title, COALESCE(old.lyrics, ''), COALESCE(old.genre, ''));
END;

CREATE TRIGGER IF NOT EXISTS songs_fts_au AFTER UPDATE ON songs BEGIN
    INSERT INTO songs_fts(songs_fts, rowid, title, lyrics, genre)
    VALUES ('delete', old.id, old.title, COALESCE(old.lyrics, ''), COALESCE(old.genre, ''));
    INSERT INTO songs_fts(rowid, title, lyrics, genre)
    VALUES (new.id, new.title, COALESCE(new.lyrics, ''), COALESCE(new.genre, ''));
END;

CREATE TABLE IF NOT EXISTS artwork_refs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    owner_kind TEXT NOT NULL,
    owner_id INTEGER NOT NULL,
    source_kind TEXT NOT NULL,
    source_path TEXT,
    embedded_song_id INTEGER REFERENCES songs(id) ON DELETE CASCADE,
    mime TEXT,
    cache_path TEXT,
    hash TEXT,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_artwork_refs_owner ON artwork_refs(owner_kind, owner_id);

CREATE TABLE IF NOT EXISTS playlists (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE,
    description TEXT,
    kind TEXT NOT NULL DEFAULT 'static',
    source_kind TEXT,
    source_key TEXT,
    visible INTEGER NOT NULL DEFAULT 1,
    expires_at TEXT,
    last_activated_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_playlists_kind_source ON playlists(kind, source_kind, source_key);

CREATE TABLE IF NOT EXISTS playlist_entries (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
    song_id INTEGER NOT NULL REFERENCES songs(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    added_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_playlist_entries_playlist_pos ON playlist_entries(playlist_id, position);

CREATE TABLE IF NOT EXISTS player_sessions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    playback_state TEXT NOT NULL,
    queue_index INTEGER,
    position_seconds REAL,
    repeat_mode TEXT NOT NULL DEFAULT 'off',
    shuffle_enabled INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS player_session_items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id INTEGER NOT NULL REFERENCES player_sessions(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    song_id INTEGER NOT NULL,
    path TEXT NOT NULL,
    title TEXT NOT NULL,
    duration_seconds REAL
);

CREATE INDEX IF NOT EXISTS idx_player_session_items_session_pos ON player_session_items(session_id, position);

CREATE TABLE IF NOT EXISTS play_history (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    song_id INTEGER NOT NULL UNIQUE REFERENCES songs(id) ON DELETE CASCADE,
    played_at TEXT NOT NULL,
    source TEXT
);

CREATE INDEX IF NOT EXISTS idx_play_history_played_at ON play_history(played_at);
