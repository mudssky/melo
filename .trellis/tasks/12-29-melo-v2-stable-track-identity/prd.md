# 稳定曲目身份标识与目录迁移/移动认亲扫描

## Goal

在落地「喜欢 ❤️ 与半星评分（`12-29-melo-v2-favorites-rating`）」等纯数据库个人偏好数据之前，建立稳定的曲目身份标识体系，确保用户未来整体迁移曲库目录、调整分类文件夹或重命名音频文件时，`songs.id` 及挂载其上的歌单、播放历史、喜欢与评分均不丢失。

## Design & Architecture

1. **数据库扩展（`migrations/sqlite/20261229000005_stable_track_identity.sql`）**：
   - 为 `songs` 表新增：
     - `root_id INTEGER REFERENCES library_roots(id) ON DELETE SET NULL`：归属曲库根目录 ID；
     - `relative_path TEXT`：相对根目录的 POSIX `/` 规范化路径；
     - `audio_hash TEXT`：跳过元数据头/尾的音频本体快速指纹；
   - 新增 `(root_id, relative_path)` 与 `audio_hash` 索引。
2. **标签无关的快速音频体指纹（`src/domain/library/audio_hash.rs`）**：
   - **FLAC 极速路径**：直接读取 `STREAMINFO` 块内置的 16 字节非零 PCM MD5（`flac-md5:<32hex>`），仅读文件头几十字节（< 0.05 ms），改歌词/改封面/改标签/挪目录/改文件名均不变；
   - **通用音频体抽样哈希（`sample-sha256:<32hex>`）**：跳过 ID3v2/ID3v1/APEv2、FLAC 元数据块或定位 MP4/M4A `mdat` 载荷区，对有效音频字节长度 + 头/中/尾各 64 KiB 抽样计算 SHA-256（< 0.3 ms），改标签/封面后依然高度稳定。
3. **存量增量静默回填**：
   - 增量扫描遇到指纹未变但缺少 `root_id` / `relative_path` / `audio_hash` 的存量歌曲时，仅补算音频体指纹并批量回填三列，不重读完整标签与封面，3,000+ 首老曲库 < 1s 完成回填。
4. **扫描期「失踪-新现」自动认亲（Move / Rename Detection）**：
   - 在新增入库与失效清理之前，先将本根目录消失路径与新发现路径配对：优先按 `audio_hash` 精确匹配（多副本按文件名优先），回退对尚未回填的老记录按 `file_size + filename` 唯一匹配；
   - 命中后原地 `UPDATE songs SET path = ?, root_id = ?, relative_path = ?, ... WHERE id = ?`，完整保留原 `song_id` 及全部外键关联（歌单、播放历史、喜欢/评分），并记录 `moved_count`；重命名整个分类目录不再触发误删告警。
5. **整库根目录迁移重绑（`PATCH /api/library/roots/{id}` 支持可选 `path`）**：
   - 当用户将整个曲库从 `/mnt/data/MusicLibrary` 搬到新挂载点时，可在单事务内直接重绑根目录路径并批量改写其下歌曲的 `path`（基于 `relative_path`），保留全部 `songs.id`。

## Checklist

- [x] 新增 SQLite migration `20261229000005_stable_track_identity.sql`
- [x] 实现 `src/domain/library/audio_hash.rs`（FLAC 原生 MD5 + ID3/APEv2/MP4 `mdat` 抽样哈希）及 `audio_hash/tests.rs`
- [x] 更新 `LibraryRepository`：`upsert_song_with_fingerprint` 写入 `root_id`/`relative_path`/`audio_hash`、批量静默回填、单曲原地重定位 `relocate_song`、整库根目录迁移 `update_library_root`
- [x] 更新 `LibraryScanManager`：接入扫描期移动认亲（`moved_count`）与存量三列轻量回填
- [x] 更新 `PATCH /api/library/roots/{id}` 支持可选 `path` 重绑并刷新 OpenAPI / `schema.d.ts`
- [x] 覆盖单元测试与集成测试（改标签指纹不变、文件夹改名/移动文件保留 `song_id` 与歌单关联、整库迁移重绑），并通过 `pnpm qa`
