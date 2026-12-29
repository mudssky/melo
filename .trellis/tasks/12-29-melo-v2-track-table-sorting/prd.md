# 统一曲目表格表头、加入时间与多维度排序（已完成并验收）

## Confirmed Decisions (2026-12-29)

1. **老歌加入时间数据清洗**：通过 SQLite migration 一次性用存量歌曲的 `file_mtime` 覆盖回填 `added_at`，使既有 3,394 首老歌的「加入时间」真实反映原本的下载/整理时间；后续新扫描入库的新歌记录入库时间，不受日后编辑标签影响。同时仍保留 `file_mtime` 排序维度。
2. **多维度排序与后端持久化记忆**：支持 `default`、`added_at`、`file_mtime`、`title`、`artist`、`rating`、`duration`、`path` 8 个维度与 `asc` / `desc` 切换；排序偏好保存在后端 SQLite `view_preferences` 表中（`GET /api/user/view-preferences` & `PUT /api/user/view-preferences/{view_key}`），跨浏览器与未来桌面端自动同步。
3. **统一可复用虚拟滚动曲目表格**：抽取通用 `TrackTable` 组件（粘性可点击排序表头 + 顶部多维排序选择器 + 虚拟滚动），统一接入全部歌曲、我喜欢的音乐、文件夹与歌单详情，且排序顺序严格联动播放列表。

## Goal

解决曲目列表跨视图体验不一致与缺少排序能力的问题：
1. **统一表头与表格形态**：「全部歌曲」「我喜欢的音乐」「文件夹」「我的歌单详情」共享一致的粘性表头与可点击排序交互，告别文件夹/歌单列表无表头、无列对齐的割裂感；
2. **补齐时间列与真实排序语义**：在 API 摘要与界面透出「加入时间」与「文件修改时间」，支持按时间倒序快速找到最新入库或最新下载的歌曲；
3. **多维度稳定排序**：覆盖日常音乐管理的高频排序维度，且排序结果直接与「播放全部 / 点击某行起播」的播放顺序保持一致。

## Current State (Codebase Reality)

经检查 SQLite `songs` 表（[20261229000001_initial.sql](file:///home/mudssky/projects/dev-workspace/apps/melo/migrations/sqlite/20261229000001_initial.sql) 与后续 migration）：
- **数据早已齐备**：`songs` 表已存有 `added_at`（入库时间 RFC3339）、`file_mtime`（磁盘文件修改时间 Unix 秒）、`title`、`artist_id`、`album_id`、`track_no`、`disc_no`、`duration_seconds`、`rating`、`is_favorite`、`rated_at`、`relative_path`、`file_size`、`format`、`bitrate`；
- **当前缺口**：
  - `LibrarySongSummary`、`FolderSongSummary`、`PlaylistPreviewSong` 均未透出 `added_at` / `file_mtime` / `album`；
  - `GET /api/library/songs` 与 `GET /api/library/search` 尚未支持 `sort_by` / `sort_order` 服务端分页排序（全曲库 3,394 首走虚拟滚动分页，必须在 SQL 层面排序才能保证跨页顺序正确）；
  - `FoldersView` 与 `PlaylistsView` 曲目列表目前无表头、无排序，且未接入虚拟滚动（根目录 3,394 首时直接渲染 DOM 会明显偏重）。

## Discussion Points（待与用户拍板）

### 1. 「加入时间」在老曲库迁移场景下该显示/排序哪个时间？

这是一个非常现实的坑：`/mnt/data/MusicLibrary` 里的 3,394 首老歌是同一分钟初次扫进 Melo 的，因此它们的 `added_at`（入库时间）几乎完全相同；而磁盘上的 `file_mtime`（文件最后修改时间）却保留了你过去几年陆续下载整理每首歌的真实时间。
- **选项 A（推荐）**：同时支持两个维度，默认把「文件时间（`file_mtime`，若为 0 回退 `added_at`）」与「入库时间（`added_at`）」区分清楚：
  - 表格默认展示一列 **「加入/文件时间」**（或在排序下拉里同时提供 **「最近入库（`added_at`）」** 和 **「文件修改时间（`file_mtime`）」** 两个选项，列表时间列跟随所选时间维度，默认优先展示 `added_at`，或者首次入库时让 `added_at` 保持真实入库时间、`file_mtime` 专门反映下载/修改时间）；
- **选项 B**：统一只用 `added_at`（新加的歌才靠前，老曲库按 `id` 区分）；
- **选项 C**：初次扫描入库时直接用 `file_mtime` 回填 `added_at`（老歌按当年下载时间排，新歌同样靠前；缺点是如果以后修改了老歌的内嵌歌词，`file_mtime` 会变，但 `added_at` 只在首次插入时写入不会变）。

### 2. 支持哪些排序维度？

建议首版统一支持以下 7 个高频维度（每项均支持 `升序 ↑ / 降序 ↓` 切换，且以 `id` 作为稳定兜底键）：
1. **默认顺序**（全曲库按最新入库或标题；文件夹按相对路径/文件名；静态歌单按歌单内手动排布 `position`）
2. **加入时间**（`added_at`）
3. **文件修改时间**（`file_mtime`）
4. **标题**（`title`）
5. **艺人**（`artist`，同艺人下按专辑/曲目号或标题次级排序）
6. **评分**（`rating`，同分按红心喜欢 & 标题次级排序）
7. **时长**（`duration_seconds`）
*(可选加项：文件名/路径 `path`、音质/码率 `bitrate`)*

### 3. 排序交互与记忆方式？
- **点表头排序 + 顶部排序下拉并存**：宽屏点列头直接切升/降序（带清晰 `↑/↓` 箭头指示），窄屏或不常显列的维度（如文件修改时间、路径）也能通过工具栏一个轻量排序选择器快速切换；
- **按视图独立记住偏好**（存 `localStorage`）：比如「全部歌曲」记住「加入时间倒序」、「文件夹」记住「文件名升序」、「我喜欢的音乐」记住「评分倒序」；
- **排序联动播放列表**：点某首歌起播或点「播放全部」时，严格按照当前排好的顺序送入播放器。

### 4. 是否顺带统一抽成可复用虚拟滚动表格组件 `TrackTable`？
- 目前「全部歌曲（`LibraryView`）」已有虚拟滚动 + 粘性表头，而「文件夹（`FoldersView`）」打开曲库根目录时一次会列出全部 3,394 首歌，未做虚拟滚动；
- 抽一个轻量通用的 `TrackTable` 组件复用到 **全部歌曲 / 我喜欢的音乐 / 文件夹 / 歌单详情**，不仅表头风格、排序箭头、红心/半星评分、标签编辑按钮彻底统一，文件夹和千首歌单也能丝滑 60fps 滚动。

## Checklist

- [x] 与用户确认时间口径（`added_at` vs `file_mtime`）、排序维度清单、默认排序与 `TrackTable` 复用范围
- [x] 后端透出 `added_at` / `file_mtime` / `relative_path` 字段，并在 SQL 分页接口新增 `sort_by` / `sort_order`、排序索引、老歌 `added_at` 一次性回填与 `view_preferences` 后端持久化表
- [x] 刷新 OpenAPI 与前端 `schema.d.ts`
- [x] 前端抽取统一粘性表头 + 可排序 + 虚拟滚动的 `TrackTable` 与 `TrackSortBar`，接入全部歌曲、我喜欢的音乐、文件夹与歌单详情
- [x] 补齐后端排序分页/稳定性单测与前端排序工具单测，跑通 `pnpm qa` 并热更新验证

## Verification Summary (2026-12-29)

- `pnpm web:build && pnpm qa && cargo deny check` 全绿（Rust 493 passed / 2 skipped，TS 17 + 33 = 50 passed，Clippy / Biome 0 warnings，OpenAPI 0 漂移，`cargo deny` 全 ok）。
- 本机 `ser8` 热更新 `melo.service` 自动执行 `20261229000007_track_sorting_and_view_prefs.sql` 实测：3,394 首存量老歌 `added_at` 精准回填为 `2020-03-24` 至 `2025-05-28` 真实磁盘修改时间，按 `added_at DESC` / `ASC` 稳定分页排序，`GET /api/user/view-preferences` 正常响应。
