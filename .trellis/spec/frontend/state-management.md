# 状态管理

> **Daemon 持有真相**。  
> **Web / TUI / CLI** 都是一等客户端缓存与命令面；TUI 不是附属缓存层。

---

## 概述

| 状态类型 | 所有者 | 传输 / 存放 |
|----------|--------|-------------|
| 曲库 / 歌单 / 队列 / 播放器权威 | Daemon + SQLite | HTTP `/api/*`、WebSocket snapshot |
| Web 服务端缓存 | TanStack Query | `apps/web` 内存；失效后重拉 |
| Web 播放 UI 缓存 | Zustand `playbackStore` | 展示与本地交互；权威靠 `applySnapshot` |
| Web 连接配置 | localStorage + env | `melo.baseUrl`、`VITE_MELO_BASE_URL` |
| TUI 视图 / 焦点 / viewport / pending | `src/tui/app.rs` 的 `App` | 仅本地 UI；业务权威仍来自 daemon |
| TUI 播放/库展示缓存 | `App` 内 snapshot 字段 | 经 `apply_*` 合并 WS/HTTP |
| CLI 一次性结果 | 进程本地 | `ApiClient` HTTP；适合单独打包的无状态进程 |

Web 技术选型：

- **Zustand** — `apps/web/src/stores/playbackStore.ts`
- **TanStack React Query** — `main.tsx` 的 `QueryClientProvider`
- **无** Redux / Pinia / Recoil

TUI 技术选型：

- **`App` 状态机** — 无全局 Redux 式 store；面板只读 `App` + 绘制
- **共享 `ApiClient`** — `src/cli/client.rs`

---

## Web 模式

### 1. Daemon → Web

1. HTTP：`api/client.ts` 解析 `ApiResponse`（`code/msg/data`）。
2. WS：`api/ws.ts` 等推送。
3. 播放：`applySnapshot`；`transport` = `ws` | `poll` | `idle`。
4. 列表：React Query；mutation 后 `invalidate`。

### 2. Web → Daemon

- 命令走 `api/player|queue|playlist|...`。
- 失败：`ApiClientError` / `lastCommandError`；失败时不假装权威已变（seek 预览除外）。

### 3. 本地 UI 放哪里

| 放 daemon / 经 API | 放 Zustand / 组件 state | 放 React Query |
|--------------------|-------------------------|----------------|
| 队列、音量、repeat、曲库行 | `queueOpen`、`seekPreviewSeconds` | 歌单列表、分页、只读配置 |
| 持久化成员关系 | 表单草稿 | health（可与 hook 并存） |

### 4. base URL

`getBaseUrl()`：localStorage `melo.baseUrl` → `VITE_MELO_BASE_URL` → `http://127.0.0.1:38123`。

### 5. PlaybackMode

- `remote`：daemon 出声  
- `local`：浏览器出声  

---

## TUI 模式（一等终端客户端）

### 1. Daemon → TUI

`src/tui/client.rs` + `run.rs`：

1. HTTP bootstrap / home 拿初始 snapshot  
2. WebSocket 推送（playback / library 等约定路径）  
3. 周期刷新兜底（约 750ms 量级，以代码为准）  
4. `App::apply_snapshot` / `apply_runtime_snapshot` / `apply_playlist_browser` 等合并  

### 2. TUI → Daemon

- 用户 Action → `ApiClient` HTTP 命令  
- pending 结构（如切歌/播列表）表达「期望中」，以 runtime 确认为准  
- **不**在 TUI 进程写 SQLite  

### 3. 只放在 `App` 的本地态

| 放 daemon | 仅 TUI `App` |
|-----------|----------------|
| 队列、音量、模式、曲库 DB | 焦点、滚动、弹层、部分输入序列 |
| 歌单成员、扫描任务进度 | 纯 UI pending 确认 |

### 4. 与 Web 的关系

- 同一 daemon 真相；允许 UI 状态模型不同  
- 新业务能力应能在 TUI 状态机中表达，而不是「仅 Web store 有字段」  

---

## CLI 模式（单独打包控制面）

- **无长驻 UI 状态**；一次命令一次进程为默认心智  
- 管理/观察经 daemon manager 或 HTTP；宕机友好错误见 `observe.rs`  
- 启动策略 `launch.rs`  
- 打包约束：不依赖 TUI `App` 或终端绘制状态  

---

## 反模式

- 不经 API 从 Web/TUI 写曲库 DB  
- 在 `apps/web` 或 `src/tui` 再开 SQLite  
- Zustand 或 `App` 双写权威队列  
- 多路并行 fetch 同一播放快照导致 version 撕裂  
- 忽略 envelope `code != 0`  
- CLI 为图省事 `use` TUI 模块导致无法单独打包  

---

## 真实锚点

- Web：`playbackStore.ts`、`api/client.ts`、`usePlaybackSync.ts`、`main.tsx`
- TUI：`src/tui/app.rs`、`src/tui/client.rs`、`src/tui/run.rs`
- CLI：`src/cli/client.rs`、`src/cli/observe.rs`、`src/cli/launch.rs`
- Daemon：`src/daemon/app.rs`、`src/core/model/`
