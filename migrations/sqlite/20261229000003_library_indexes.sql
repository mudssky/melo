-- 保留 file_mtime 作为 Unix 秒数。旧库 NULL 强制首次重读内嵌元数据与 sidecar。
ALTER TABLE songs ADD COLUMN scan_fingerprint INTEGER;

-- 专辑身份由标题、专辑艺术家、年份共同确定。既有歌曲在指纹升级后的首次扫描重新归组。
CREATE INDEX IF NOT EXISTS idx_albums_identity ON albums(title, album_artist_id, year);

-- 外置封面没有 embedded_song_id 外键；清理不再归属于任何歌曲的引用。
DELETE FROM artwork_refs WHERE owner_kind = 'song'
    AND NOT EXISTS (SELECT 1 FROM songs WHERE id = artwork_refs.owner_id);
CREATE TRIGGER IF NOT EXISTS songs_cleanup_artwork AFTER DELETE ON songs BEGIN
    DELETE FROM artwork_refs WHERE owner_kind = 'song' AND owner_id = old.id;
END;

-- 保留原有触发器和外部内容表。trigram 支持中文及英文子串 LIKE，不改变页面查询语义。
DROP TABLE songs_fts;
CREATE VIRTUAL TABLE songs_fts USING fts5(
    title, lyrics, genre, content='songs', content_rowid='id', tokenize='trigram'
);
INSERT INTO songs_fts(songs_fts) VALUES('rebuild');
