# 远端三件套离线缓存闭环、统一音质策略与本地曲库显式迁移

## Goal

打通桌面端远端模式的「播放命中缓存优先 + 边播边存」管线，合并流式音质与离线缓存音质策略（消除 OS/设备刻板文案），区分 `Auto LRU` 与 `Pinned` 永久离线，并提供显式的「从远端缓存迁移到本地曲库」工具，实现远端听歌离线可用与本地曲库无污染沉淀的完整闭环。

---

## 一、播放命中缓存优先与边播边存管线

### 1.1 `AutoCacheMode` 缓存策略开关

在 `RemoteServerProfile` 与 `DesktopPrefs` 中新增向后兼容字段（`#[serde(default)]`）：

- `auto_cache_mode: AutoCacheMode`
  - `auto`（默认）：远端模式播放未命中缓存的曲目时，流式边下边播并同步写入暂存分片，完整 EOF 后原子落盘进 `Auto LRU` 缓存池并尽力拉取去重封面与原样歌词；
  - `manual`：仅在用户显式点击「固定离线（Pin）」或手动缓存时落盘，常规在线听歌不自动写入；
  - `off`：关闭自动缓存（已存在的固定离线/缓存曲目仍可优先命中播放）。

### 1.2 默认缓存策略去刻板化

- 移除 `src-tauri/src/config.rs` 中按宿主操作系统硬编码推荐（`cfg!(target_os = "macos")` 等）的 `device_default_cache_policy`，替换为中性默认策略 `default_cache_policy()`：
  - 默认音质：`OfflineCacheQuality::Original`（与桌面端默认流媒体音质一致）
  - 默认封装：`OfflineCacheFormat::Original`
  - 默认 Auto LRU 上限：`2048 MiB`（`2 GiB`）
- 全仓 UI 与文档文案严格按**网络带宽与本地存储空间场景**描述（如「局域网 / 大容量存储」「移动网络 / 省空间」），绝不出现操作系统或设备刻板推荐语。

### 1.3 `OfflineCacheManager` 缓存查询与原子提交

- `find_cached_audio(profile_id, song_id) -> Option<OfflineTrackEntry>`：
  - 在加锁下校验磁盘明文音频文件真实存在（防止索引残留死链）；
  - 若同一 `song_id` 存在多个音质副本，优先匹配期望音质（否则优先无损原档 > Pinned > 最近访问）；
  - 命中后即时更新 `last_accessed_ms` 并持久化，保证 Auto LRU 淘汰准确反映真实听歌热度。
- `commit_staged_audio_file(...)`：
  - 供流式边播边存管线在收到完整 EOF（且字节数与 `Content-Length` 一致、未被取消）后将同目录 `.part` 暂存文件原子重命名入池，并同步落盘去重封面与歌词、执行 `evict_auto_lru` 与孤立资源回收；
  - 切歌中断、网络错误或流截断时由 RAII Guard 自动删除 `.part` 临时文件，绝不污染缓存索引或残留损坏音频。

### 1.4 `NativePlayerState` 播放集成

- 扩展 `NativeQueueTrack`（全部新增字段 `#[serde(default)]` 向后兼容）：
  - `profile_id: Option<String>`
  - `audio_hash: Option<String>`
  - `artwork_url: Option<String>`
  - `lyrics_url: Option<String>`
  - `cache_quality: Option<OfflineCacheQuality>`
  - `cache_format: Option<OfflineCacheFormat>`
  - `auto_cache_on_play: Option<bool>`
- `DesktopPlaybackStateEvent` 新增 `playing_from_cache: bool` 标记当前曲目是否直接由离线缓存命中播放。
- `load_and_run_track` 执行顺序：
  1. 若 `local_path` 存在有效文件 → 本地直读；
  2. 若存在 `profile_id` 且 `OfflineCacheManager` 命中有效缓存文件 → 直接 `AudioStartSource::FilePath(cached_path)` 零流量离线瞬播并刷新 LRU；
  3. 缓存未命中 → 发起远端 HTTP `ProgressiveFileSource` 边下边播；当有效 `auto_cache_mode == Auto` 且未显式关闭时，边写入 Progressive 播放源边写入 `.part` 暂存文件，待 `writer.finish()` 完成后在后台尽力抓取封面与歌词并原子提交入 `Auto LRU`。

---

## 二、统一流式与离线缓存音质策略

- 桌面端流式播放音质（`streamQuality`）与远端 Profile 的离线缓存音质保持语义统一（`original` / `high` / `balanced` / `saver`）；
- 新建远端档案时默认沿用当前流式音质，支持显式自定义，并在设置页与远端档案面板中提供一键同步与中性场景说明；
- 播放音频浮窗（`AudioStatusPopover`）与远端缓存列表展示：
  - 缓存命中状态 / `Auto LRU` vs `Pinned` 徽章；
  - `原档无损` vs `转码副本` 音质来源徽章；
  - 一键「固定离线（Pin）」/「取消固定」。

---

## 三、显式「迁移远端缓存到本地曲库」工具契约

### 3.1 Tauri IPC 命令与 DTO

新增 `desktop_migrate_offline_cache_to_local(req: MigrateOfflineCacheRequest) -> Result<OfflineMigrationReport, String>`：

- `MigrateOfflineCacheRequest`：
  - `profile_id: Option<String>`：指定远端 Profile ID，传 `None` 表示汇总迁移全部远端档案缓存；
  - `scope: OfflineMigrationScope`：`pinned_only`（仅已固定离线，默认） | `all_cached`（全部缓存）；
  - `mode: OfflineMigrationMode`：`copy`（复制，默认安全） | `hardlink`（同分区硬链接，跨分区 `EXDEV` 自动回退复制） | `move`（移动并清理对应缓存索引与孤立封面/歌词）；
  - `target_dir: String`：目标本地音乐目录（通过 `desktop_pick_music_folder` 选择）；
  - `prefer_original_when_online: bool`：对转码副本在联网时尝试拉取远端原档无损落地，离线或失败时优雅回退迁移本地转码副本。
- `OfflineMigrationReport`（所有 `u64` 字段标注 `#[specta(type = specta_typescript::Number)]`）：
  - `migrated_count: u32`
  - `skipped_count: u32`
  - `failed_count: u32`
  - `lossless_count: u32`
  - `transcoded_count: u32`
  - `total_bytes: u64`
  - `target_dir: String`
  - `errors: Vec<String>`

### 3.2 目录结构、安全与冲突策略

- 迁移落盘目录按标准曲库结构组织：`target_dir/<Artist>/<Album>/<Track>.<ext>`（无专辑名时为 `target_dir/<Artist>/<Track>.<ext>`）；
- 同步落盘同干名歌词（`<Track>.<lrc|ttml|...>`）与专辑目录封面（`cover.<jpg|png|webp>`）；
- 严格路径清洗：禁止路径穿越（`..`、`/`、`\`、控制字符与非法文件名字符），空段回退安全占位名；
- 冲突防覆盖：
  - 与目标目录中已存在且内容完全一致（大小与 SHA-256 相同）的既有文件视为幂等跳过（`skipped_count += 1`）；
  - 同批次重名或目标位置存在不同内容文件时自动追加 `(2)`、` (3)` 后缀，绝不覆盖用户现有曲库文件。

### 3.3 前端迁移向导交互

- 在 `DesktopRemotePanel.tsx` 提供显式「迁移远端缓存到本地曲库」弹窗/面板：
  - 选择来源档案（指定档案或全部远端档案）、通过系统目录选择器选取本地音乐目录；
  - 选择范围（`仅已固定 Pinned` / `全部缓存`）、方式（`复制（推荐）` / `硬链接（同盘秒迁）` / `移动`）及可选「联网优先拉取原档无损」；
  - 实时预览待迁曲目总数、原档无损与转码副本拆分及预估体积；
  - 执行后展示详细迁移报告；当前处于本机模式时提供一键触发本地曲库增量扫描，处于远端模式时引导一键切换本机模式扫描。

---

## 四、验收清单（Acceptance Checklist）

- [x] `src-tauri/src/config.rs` 新增 `AutoCacheMode`（`#[serde(default)]` 向后兼容）并移除 OS/设备刻板默认策略
- [x] `OfflineCacheManager` 实现 `find_cached_audio`（校验磁盘文件存在并刷新 LRU 时间戳）与 `commit_staged_audio_file`（仅完整 EOF 原子提交）
- [x] `NativePlayerState` 接入缓存命中优先直读 + 远端未命中时 `Auto` 边播边存（含尽力拉取封面/歌词与中断自动清理 `.part`）
- [x] `desktop_migrate_offline_cache_to_local` 命令落地并支持 `PinnedOnly`/`AllCached`、`Copy`/`Hardlink`/`Move`、路径清洗、重名防覆盖与原档/转码统计
- [x] Rust 单元测试覆盖缓存命中 + LRU 刷新、流式完整提交与中断防污染、全模式迁移边界场景，且通过 `cargo fmt` / `cargo clippy -D warnings` / `cargo test`
- [x] 全仓审查清除 `"macOS 推荐"` / `"台式机推荐"` 等 OS/设备刻板文案，统一为中性网络/存储场景描述
- [x] 前端完成 `AudioPlaybackBridge` / `playerStore` 传参接线、`AudioStatusPopover` 缓存状态与一键 Pin、以及 `DesktopRemotePanel` 统一音质策略与迁移工具 UI
- [x] 通过 `pnpm --filter @melo/web test`、`pnpm typecheck` 与 `pnpm lint:ts`
