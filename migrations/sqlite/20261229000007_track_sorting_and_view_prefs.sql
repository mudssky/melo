-- 1. 一次性数据清洗：将存量历史曲目的 added_at 回填为磁盘文件修改时间（file_mtime），
--    使迁移入库的数千首老歌按加入时间倒序时能够真实反映原本下载/整理时间；
--    后续新扫描入库的新歌继续记录入库时刻，不受修改内嵌标签影响。
UPDATE songs
SET added_at = strftime('%Y-%m-%dT%H:%M:%SZ', file_mtime, 'unixepoch')
WHERE file_mtime > 0;

-- 2. 曲库多维度分页排序索引
CREATE INDEX IF NOT EXISTS idx_songs_added_at ON songs(added_at DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_songs_file_mtime ON songs(file_mtime DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_songs_rating_fav ON songs(rating DESC, is_favorite DESC, id ASC);
CREATE INDEX IF NOT EXISTS idx_songs_duration ON songs(duration_seconds ASC, id ASC);

-- 3. 视图排序偏好持久化表（按视图键跨浏览器/桌面端同步排序记忆，纯 SQLite 不受 read_only 限制）
CREATE TABLE IF NOT EXISTS view_preferences (
    view_key TEXT PRIMARY KEY,
    sort_by TEXT NOT NULL DEFAULT 'default',
    sort_order TEXT NOT NULL DEFAULT 'desc',
    updated_at TEXT NOT NULL
);
