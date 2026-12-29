-- 稳定曲目身份标识：支持整库根目录迁移（root_id + relative_path）与库内挪目录/改文件名自动认亲（audio_hash）。
ALTER TABLE songs ADD COLUMN root_id INTEGER REFERENCES library_roots(id) ON DELETE SET NULL;
ALTER TABLE songs ADD COLUMN relative_path TEXT;
ALTER TABLE songs ADD COLUMN audio_hash TEXT;

CREATE INDEX IF NOT EXISTS idx_songs_root_rel ON songs(root_id, relative_path);
CREATE INDEX IF NOT EXISTS idx_songs_audio_hash ON songs(audio_hash);
