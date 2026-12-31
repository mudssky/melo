# 跨操作系统曲库整库迁移与路径重绑增强（Linux ↔ Windows / macOS）

## Background

Melo v2 的曲库数据模型已将核心业务关联（歌单、播放历史/统计、收藏/评分、自定义字段、声纹与刮削锁定）统一绑定到稳定的 `songs.id`，并在 `songs` 表中持久化了 POSIX `/` 风格的 `relative_path`；`LibraryRepository::update_library_root` 也已支持在单事务中按 `relative_path` 重绑整库路径。

但代码审计发现，当用户将整份音乐目录与 `melo.db`（及可选 `config.toml`）在 **Linux / macOS 与 Windows 之间跨系统迁移**时，仍存在 4 个细节边界：

1. **双向跨 OS 路径剥离不对称**：`compute_relative_path` 依赖 `std::path::Path::strip_prefix`，在 Linux → Windows 方向可用，但在 Windows → Linux 方向上反斜杠 `\` 不会被 POSIX `Path` 当成分隔符，导致外置歌词（`songs.lyrics_source_path`）与外置封面（`artwork_refs.source_path`）重绑遗漏；且拼接目标路径时若目标为 Windows 盘符路径，应统一按目标根风格输出分隔符。
2. **旧机器缩略图缓存路径未失效**：`update_library_root` 重绑后，`artwork_refs.cache_path` 仍保留旧机器的绝对路径，应同步置空以触发按需重建。
3. **播放会话队列快照路径未同步**：`player_session_items.path` 仍指向旧路径，首次恢复播放会话时可能找不到文件。
4. **`config.toml` 宿主工具路径跨机移植体验**：若移植过来的 `config.toml` 中配置了旧机器专属的 `stream.ffmpeg_path`（如 Linux 绝对路径移到 Windows），当前 `resolve_ffmpeg_bin` 会直接返回不存在的 `Configured` 路径而不是回退探测当前宿主机 `PATH`，导致转码与下载静帧能力意外不可用。

## Goal

1. **双向跨操作系统路径规范化与重绑**（`src/domain/library/repository/roots.rs`）：
   - 实现平台无关的路径段剥离函数（同时识别 `/` 与 `\`，支持 Windows 盘符大小写不敏感匹配如 `D:\Music` vs `d:/music/...`），使 Linux → Windows 与 Windows → Linux 双向迁移均能准确剥离并重绑 `songs.path`、`songs.lyrics_source_path` 与 `artwork_refs.source_path`；
   - 按新根目录的路径风格（Windows 盘符/UNC 使用 `\`，POSIX 路径使用 `/`）拼接重绑后的目标路径，确保在任意宿主上执行的离线/在线重绑都输出一致路径。
2. **完整清理/重绑附属路径引用**：
   - 在 `update_library_root` 同一 `BEGIN IMMEDIATE` 事务内，清空受影响曲目关联的 `artwork_refs.cache_path`（按需重建本地缓存）；
   - 同步重写 `player_session_items.path` 中命中旧根目录前缀的条目，保证迁移后首开即可恢复上次播放队列。
3. **外部工具配置路径跨机容错自愈**（`src/domain/tools/mod.rs`）：
   - 当 `settings.stream.ffmpeg_path` 配置的显式路径在当前机器磁盘上不存在时，记录一次清晰 warning 并自动回退至 `{data_dir}/tools/ffmpeg` 或当前宿主机系统 `PATH`（而显式环境变量 `MELO_FFMPEG_BIN` 仍保持显式优先语义）。
4. **跨 OS 迁移测试与文档指引**：
   - 补充纯单元测试覆盖 Linux → Windows 与 Windows → Linux 双向重绑（含中文文件名、嵌套子目录、外置 `.lrc`、外置封面、`artwork_refs.cache_path` 置空、`player_session_items.path` 重写）以及失效 `stream.ffmpeg_path` 自动回退 `PATH`。

## Acceptance Criteria

- [x] `compute_relative_path` 与路径拼接逻辑支持跨平台双向剥离（兼容 `/` 与 `\` 及 Windows 盘符大小写），Linux → Windows 与 Windows → Linux 双向重绑均能完整更新 `songs.path`、`songs.lyrics_source_path`、`artwork_refs.source_path` 且保持 `songs.id` 不变。
- [x] `update_library_root` 变更根目录路径时，在同一事务内清空受影响 `artwork_refs.cache_path` 并同步重写 `player_session_items.path`。
- [x] `domain::tools::resolve_ffmpeg_bin` 在 `config.toml` 中配置的 `stream.ffmpeg_path` 于当前机器不存在时自动回退托管目录/系统 `PATH` 并记录告警日志。
- [x] 补齐跨 OS 双向重绑、缓存置空、会话队列重绑与 `ffmpeg` 路径回退单元测试，全量 `cargo test` 与 `cargo clippy --tests -- -D warnings` 通过。
