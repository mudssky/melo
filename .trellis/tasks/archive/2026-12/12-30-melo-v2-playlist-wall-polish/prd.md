# 我的歌单总览墙视觉升级（自动四宫格拼贴与多视图切换）

## Goal

彻底改善「我的歌单」总览页目前仅有 `40×40` 渐变小图标卡片、视觉单调的问题，让歌单总览拥有与专辑墙一致的封面质感与高效视图切换体验。

## 优化方向

1. **自动 2×2 四宫格封面拼贴**：
   - 若歌单已上传自定义封面（`cover_blob_sha256`），优先显示高清大图封面；
   - 否则由后端在歌单摘要与曲库文件夹摘要中附带最多 4 个代表曲目 `cover_song_ids`（按封面 `hash` / 专辑去重优先），前端自动渲染智能拼贴：
     - 0 张：克制渐变底 + 类型图标；
     - 1 张：满幅单图；
     - 2 张：左右对半（1×2）；
     - 3 张：左 1 大 + 右 2 上下叠；
     - 4 张：2×2 四宫格。
2. **多展示视图与偏好记忆**：
   - 支持「封面大卡片墙（默认，1:1 大封面 + 底部精简信息）」与「紧凑详情列表（带可排序表头）」2 种视图切换，并持久化记忆上次选择与排序偏好；
   - 卡片/列表补充总曲目数、累计总时长、更新时间（自建/固定歌单用 `playlists.updated_at`，未固定曲库目录用目录下曲目 `MAX(added_at)`）、歌单类型标识；
   - 封面悬停右下角提供「一键播放」圆钮，其余操作（另存静态快照、导出、删除、以及已持久化歌单的「更换/清除封面」）统一收纳进 `···` 快捷菜单。
3. **搜索、排序与虚拟滚动**：
   - 顶栏补充搜索与排序（最近更新 / 曲目最多 / 名称），接入虚拟滚动与图片异步解码懒加载。

## Acceptance Criteria

- [x] 后端歌单摘要与文件夹摘要返回代表 `cover_song_ids`（最多 4 个）与总时长统计，刷新 OpenAPI 与前端类型
- [x] 前端歌单总览支持自定义大封面与自动 2×2 拼贴封面，支持卡片墙 / 详情列表切换并持久化偏好
- [x] 顶栏支持搜索、筛选与排序，操作按钮收纳整洁，支持虚拟滚动与图片懒加载
- [x] 补齐前后端单测并通过 `pnpm qa`

## Delivery Notes

- **实际交付**：
  - 后端在 `PlaylistSummary` / `PlaylistSummaryResponse`、`LibraryFolderItem` 及批量查询（`list_visible`、`summarize_folders_batch`、`browse_library_folders`、`summarize_by_query`）中新增按封面内容哈希/专辑去重后的最多 4 个 `cover_song_ids`、累计 `total_duration_seconds` 与统一口径的 `updated_at`（持久化歌单取 `playlists.updated_at`，未固定文件夹取 `MAX(added_at)`），并同步刷新 `docs/openapi/melo.openapi.json` 与 `apps/web/src/api/schema.d.ts`。
  - 前端新增 `playlistWallLayout.ts`（视图/排序偏好持久化、筛选排序纯函数、虚拟化列宽行高计算、总时长与日期格式化）与 `PlaylistCoverCollage.tsx`（自定义高清大图优先 + 0/1/2/3/4 张自适应智能拼贴、异步解码懒加载与错误降级）。
  - 重构 `AlbumsAndPlaylistsView.tsx`：默认 1:1 大封面卡片墙 + 紧凑详情列表（带可排序表头）双视图切换，接入 `@tanstack/react-virtual` 虚拟滚动，顶栏集成搜索与排序，悬停一键播放 + `···` 快捷菜单（含立即播放、更换/清除自定义封面、另存静态快照、导出歌单、删除歌单）。
- **验证证据**：
  - 新增后端集成测试 `tests/integration/playlist_api.rs`（`playlist_and_folder_summaries_return_deduped_covers_duration_and_updated_at`）与前端单测 `playlistWallLayout.test.ts`、`PlaylistCoverCollage.test.tsx`；
  - `pnpm qa` 全绿（Rust 519 passed、TS 24 + 75 passed、Clippy/Biome/TypeScript/OpenAPI 检查通过），`pnpm web:build` 构建成功。
- **规范**：无需更新 — 视图布局、封面去重与 OpenAPI 同步规则均已由现有 `AGENTS.md`、测试与 `pnpm qa` 门禁兜底。
