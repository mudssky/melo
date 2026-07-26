# TUI 多视图浏览

## 背景与目标

一期设计 §12.1 要求 TUI 核心视图：Songs / Artists / Albums / Queue / Playlists / Search / Settings / Help。
当前 TUI 是 **playlist-first 单视图**（`src/tui/ui/sidebar.rs:9` 写死 `["Songs","Playlists","Queue"]`），
实际只渲染 Playlist 列表 + Preview + Help，**缺 Songs/Artists/Albums/Search/Settings 独立视图**。

## 现状证据

- `src/tui/ui/sidebar.rs:9` — 硬编码 `["Songs", "Playlists", "Queue"]`，但 Songs/Queue 无实际视图
- `src/tui/app.rs` — `FocusArea` 只有 PlaylistList/PlaylistPreview，无 Songs/Artists/Albums 焦点
- `src/tui/run.rs:493-632` — 渲染只处理 Playlist 区域
- `src/tui/event.rs:8` — 有 `OpenSearch` action 但无 search 视图实现
- 一期 §12.1 明确 8 视图，当前仅 Playlists + Help 可用

## 范围

### In scope

补齐以下视图（按优先级）：

1. **Songs** — 全库歌曲列表（调 `GET /api/library/songs`），支持滚动/选中
2. **Search** — `OpenSearch` action 落地，输入框 + 结果列表（调 `GET /api/library/search`）
3. **Artists** — 艺术家列表（调 `GET /api/library/artists`），选中显示该艺术家歌曲
4. **Albums** — 专辑列表（调 `GET /api/library/albums`），选中显示该专辑歌曲
5. **Queue** — 当前 queue 视图（调 `GET /api/queue`，复用已有 WS 推送）
6. **Settings** — 只读展示当前配置（调 `GET /api/system/config`）

### Out of scope

- 不做封面图片渲染（一期 §12.3 增强项，已有占位）
- 不重写 playlist-first 主流程
- 不改 keymap 核心机制（复用现有 action-driven keymap）
- 不做 Web 前端（一期 §14.2）

## 验收标准

- [ ] `Tab` / 数字键能切换 Songs/Artists/Albums/Playlists/Queue/Search/Settings/Help
- [ ] Songs 视图分页加载（调 library list API）
- [ ] Search 视图输入查询后显示结果
- [ ] Artists/Albums 选中后联动显示对应歌曲
- [ ] Queue 视图实时反映 WS 推送
- [ ] Settings 视图只读展示脱敏配置
- [ ] `tests/tui_multi_view.rs` 覆盖视图切换与数据加载
- [ ] `pnpm qa` 通过

## 并行边界

- **own**: `src/tui/view/`（新建目录）、`src/tui/app/view_*.rs`（新建）、`tests/tui_multi_view.rs`
- **own（区块）**: `src/tui/app.rs::FocusArea`（扩展）、`src/tui/ui/sidebar.rs`（视图列表）、`src/tui/event.rs`（新 action）、`src/tui/run.rs`（渲染分支）
- **read_only**: `src/tui/keymap.rs`、`src/tui/ws_client.rs`、`src/api/*`（消费 HTTP/WS）

## 依赖

- **依赖 `phase1-library-surface`**：Songs/Artists/Albums/Search 需要 `/api/library/*`
- **依赖 `phase1-control-plane-gaps`**：Settings 需要 `/api/system/config`
- 可先搭视图骨架（mock 数据），后端 API 合并后接真实调用

## 并行性

视图骨架（布局 + 状态机）可 **立即并行** 开发，不阻塞后端。
真实数据接入在后端 PR 合并后，作为本任务的收尾阶段。

## 来源

- 一期设计：§12（TUI 设计）、§12.1（核心视图）、§12.2（交互原则）
- 父任务：`07-25-melo-phase1-design-gaps`
- 迁移日期：2026-07-25
