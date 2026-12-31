-- 20261231000018: 自动刮削目录策略、曲目状态/人工锁定/纯音乐标记与待复核缓存。

ALTER TABLE library_roots ADD COLUMN auto_scrape_enabled INTEGER NOT NULL DEFAULT 0;
ALTER TABLE library_roots ADD COLUMN auto_scrape_imported_after TEXT;

ALTER TABLE songs ADD COLUMN auto_scrape_status TEXT NOT NULL DEFAULT 'none';
ALTER TABLE songs ADD COLUMN scrape_locked INTEGER NOT NULL DEFAULT 0;
ALTER TABLE songs ADD COLUMN is_instrumental INTEGER NOT NULL DEFAULT 0;
ALTER TABLE songs ADD COLUMN last_scraped_at TEXT;
ALTER TABLE songs ADD COLUMN scrape_attempts INTEGER NOT NULL DEFAULT 0;
ALTER TABLE songs ADD COLUMN auto_scrape_review_json TEXT;

CREATE INDEX IF NOT EXISTS idx_songs_auto_scrape_status
    ON songs (auto_scrape_status, last_scraped_at);
