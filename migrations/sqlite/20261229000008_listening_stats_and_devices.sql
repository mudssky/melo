-- 听歌统计与多设备管理底座：
-- 1. client_devices：记录访问 Melo 的各类终端设备，支持用户起自定义昵称并统一关联历史播放记录。
-- 2. play_events：追加式播放事件流水（绑定 song_id 与稳定 audio_hash，支持后续任意调整有效播放/听完口径或按年汇总）。

CREATE TABLE IF NOT EXISTS client_devices (
    device_id TEXT PRIMARY KEY,
    nickname TEXT,
    default_name TEXT NOT NULL,
    client_kind TEXT NOT NULL DEFAULT 'web',
    platform TEXT,
    user_agent TEXT,
    first_seen_at TEXT NOT NULL,
    last_seen_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS play_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    song_id INTEGER REFERENCES songs(id) ON DELETE SET NULL,
    audio_hash TEXT,
    song_title TEXT NOT NULL,
    song_artist TEXT,
    song_album TEXT,
    context_kind TEXT NOT NULL DEFAULT 'library',
    context_key TEXT,
    context_label TEXT,
    device_id TEXT REFERENCES client_devices(device_id) ON DELETE SET NULL,
    device_name_snapshot TEXT,
    output_target TEXT NOT NULL DEFAULT 'browser',
    stream_quality TEXT,
    started_at TEXT NOT NULL,
    ended_at TEXT NOT NULL,
    listened_seconds REAL NOT NULL DEFAULT 0,
    track_duration_seconds REAL,
    completed INTEGER NOT NULL DEFAULT 0,
    skipped INTEGER NOT NULL DEFAULT 0,
    effective_play INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_play_events_song_started
    ON play_events(song_id, started_at DESC);
CREATE INDEX IF NOT EXISTS idx_play_events_hash_started
    ON play_events(audio_hash, started_at DESC);
CREATE INDEX IF NOT EXISTS idx_play_events_context_started
    ON play_events(context_kind, context_key, started_at DESC);
CREATE INDEX IF NOT EXISTS idx_play_events_device_started
    ON play_events(device_id, started_at DESC);
CREATE INDEX IF NOT EXISTS idx_play_events_started_at
    ON play_events(started_at DESC);
