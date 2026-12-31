-- 为 artwork_refs 补充封面原始体积与分辨率元数据，支持免磁盘 IO 查询大封面与低清封面分布
ALTER TABLE artwork_refs ADD COLUMN byte_size INTEGER;
ALTER TABLE artwork_refs ADD COLUMN width INTEGER;
ALTER TABLE artwork_refs ADD COLUMN height INTEGER;
