-- 曲目个人偏好（纯 SQLite 持久化，不默认写回只读音频原文件）：
-- is_favorite: 0/1 独立红心收藏开关
-- rating: 0..=10（0=未评分，1..=10 对应 0.5..=5.0 半星评分）
ALTER TABLE songs ADD COLUMN is_favorite INTEGER NOT NULL DEFAULT 0;
ALTER TABLE songs ADD COLUMN rating INTEGER NOT NULL DEFAULT 0;
ALTER TABLE songs ADD COLUMN rated_at TEXT;

CREATE INDEX IF NOT EXISTS idx_songs_favorite ON songs(is_favorite) WHERE is_favorite != 0;
CREATE INDEX IF NOT EXISTS idx_songs_rating ON songs(rating) WHERE rating > 0;
