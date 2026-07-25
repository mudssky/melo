# 状态管理

> **Daemon 持有真相**；Web / TUI / CLI 只做客户端缓存与命令。

---

## 概述

| 状态类型 | 所有者 | 传输 / 存放 |
|----------|--------|-------------|
| 曲库 / 歌单 / 队列 / 播放器权威 | Daemon + SQLite | HTTP `/api/*`、WebSocket snapshot |
| Web 服务端缓存 | TanStack Query | `apps/web` 内存；失效后重拉 daemon |
| Web 播放 UI 缓存 | Zustand `playbackStore` | 仅展示与本地交互；权威靠 `applySnapshot` |
| Web 连接配置 | localStorage + env | `melo.baseUrl`、`VITE_MELO_BASE_URL` |
| TUI 视图/焦点/viewport | `src/tui/app.rs` 的 `App` | 仅本地 |
| CLI 一次性结果 | 进程本地 | `ApiClient` HTTP |

技术选型（Web 现状）：

- **Zustand** — `apps/web/src/stores/playbackStore.ts`
- **TanStack React Query** — `main.tsx` 的 `QueryClientProvider`
- **无** Redux / Pinia / Recoil

---

## Web 模式

### 1. Daemon → Web

1. HTTP：`api/client.ts` 解析 `ApiResponse` envelope（`code/msg/data`）。
2. WS：`api/ws.ts` 等推送播放/库变更（与后端广播约定对齐）。
3. 播放快照写入 store：`applySnapshot`；`transport` 标记 `ws` | `poll` | `idle`。
4. 曲库/歌单列表：React Query 缓存；mutation 成功后 `invalidate` 相关 queryKey。

### 2. Web → Daemon

- 播放/队列/歌单命令走 `api/player.ts`、`api/queue.ts`、`api/playlist.ts` 等。
- 失败：`ApiClientError` + `lastCommandError`（或页面级错误 UI）；**不要**在失败时假装权威状态已变（seek 预览等短暂乐观 UI 除外，且松手后以 HTTP 为准）。

### 3. 本地 UI 状态放哪里

| 放 daemon / 经 API | 放 Zustand / 组件 state | 放 React Query |
|--------------------|-------------------------|----------------|
| 队列、音量、repeat、曲库行 | `queueOpen`、`seekPreviewSeconds`、面板开合 | 歌单列表、歌曲分页、settings 只读配置 |
| 持久化成员关系 | 表单草稿（提交前） | health 轮询结果（可与专用 hook 并存） |

### 4. base URL 优先级

`getBaseUrl()`（`api/client.ts`）：

1. localStorage `melo.baseUrl`
2. `VITE_MELO_BASE_URL`
3. 默认 `http://127.0.0.1:38123`

Desktop sidecar 与此默认端口对齐；可用 `daemon_base_url` invoke 查询壳侧解析值。

### 5. PlaybackMode

- `remote`：daemon 出声  
- `local`：浏览器 `HTMLAudioElement` 出声  
共控与点歌语义以 player feature 实现为准；状态字段在 `playbackStore`。

---

## TUI / CLI 附录

### Daemon → TUI

`src/tui/client.rs` + `run.rs`：HTTP bootstrap → WS → 周期 home 刷新 → `App::apply_*`。

### TUI → Daemon

用户动作经 `ApiClient` 变 HTTP 命令；pending 结构跟踪期望直至 runtime 确认。

### CLI

管理/观察命令对接 daemon；友好错误见 `src/cli/observe.rs`；启动策略 `launch.rs`。

---

## 反模式

- 不经 API 从 Web/TUI 直接写曲库 DB
- 在 `apps/web` 或 `src/tui` 再开 SQLite
- Zustand 里复制一份「完整曲库」当权威且与 daemon 双写
- 多个平行 store 各自 fetch 同一播放快照导致版本撕裂
- 忽略 envelope `code != 0` 仍当成功写 UI

---

## 真实锚点

- `apps/web/src/stores/playbackStore.ts`
- `apps/web/src/api/client.ts`
- `apps/web/src/features/player/usePlaybackSync.ts`
- `apps/web/src/main.tsx`
- `src/tui/app.rs`、`src/tui/client.rs`
- `src/daemon/app.rs`（`AppState`）
- `src/core/model/`（player / tui snapshot）
