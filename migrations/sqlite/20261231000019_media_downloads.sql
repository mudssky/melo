-- 20261231000019: YouTube / Bilibili 媒体下载任务记录表（与 JobLoom 队列协同）。

CREATE TABLE IF NOT EXISTS media_download_tasks (
    id TEXT PRIMARY KEY,
    jobloom_job_id TEXT,
    jobloom_run_id TEXT,
    url TEXT NOT NULL,
    source_platform TEXT NOT NULL,
    source_id TEXT,
    mode TEXT NOT NULL DEFAULT 'audio_only',
    title TEXT NOT NULL,
    artist TEXT,
    album TEXT,
    uploader TEXT,
    cover_url TEXT,
    target_dir TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'queued',
    phase TEXT,
    progress_percent INTEGER NOT NULL DEFAULT 0,
    output_audio_path TEXT,
    output_mv_path TEXT,
    output_danmaku_path TEXT,
    output_lyrics_path TEXT,
    song_id INTEGER,
    error_message TEXT,
    options_json TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_media_download_tasks_status_created
    ON media_download_tasks (status, created_at DESC);
