# Hook 规范

> Web 使用 **React hooks** 与 **TanStack Query**。TUI 无 hooks，见附录。

---

## 概述

| 类别 | 位置 / 示例 | 职责 |
|------|-------------|------|
| 播放同步 | `features/player/usePlaybackSync.ts` | WS/轮询 → `playbackStore.applySnapshot` |
| 本地出声 | `features/player/useLocalAudio.ts`、`localAudio.ts` | browser `HTMLAudioElement` 路径 |
| 健康检查 | `api/useHealth.ts` | daemon 可达性 |
| 服务端数据 | React Query（`main.tsx` 的 `QueryClient`） | 曲库/歌单等缓存与失效 |
| 组合逻辑 | feature 内 `use*` | 只服务本域 UI |

命名：**允许且鼓励** `useX` 前缀（React 约定）。

---

## 模式（Web）

### 1. 数据获取

- 列表/详情类：**React Query**（`useQuery` / `useMutation`），queryKey 按资源稳定命名。
- 默认 `refetchOnWindowFocus: false`（见 `main.tsx`），避免抢焦点刷爆 daemon。
- 传输与 envelope 解析集中在 `api/client.ts`；hooks 调用 `api/*` 模块函数，不复制 fetch 样板。

### 2. 播放与实时性

- 权威播放快照：WS / HTTP → `applySnapshot`，**不要**在 hook 里另造第二套「真相」队列模型。
- `usePlaybackSync` 负责通道（`transport` / `wsConnected`）与快照合并。
- local 模式出声与 remote 共控语义以 player feature 与 store 的 `PlaybackMode` 为准。

### 3. 副作用边界

- 订阅 WS、定时器、`HTMLAudioElement` 的生命周期在 hook 的 `useEffect` 中成对清理。
- 不要在 render 相位发命令或写 localStorage（设置表单的保存动作放事件处理）。

### 4. 可测试性

- hooks 依赖的 `fetch` / 客户端在测试中 mock（见 `AppShell.test.tsx`、feature 测试）。
- 纯函数（如 `formatTime`）与 hook 解耦，便于 `*.test.ts` 单测。

---

## 反模式（Web）

- 在每个组件里 `useEffect` + 裸 `fetch` 复制 envelope 解析
- hook 内直接 `new WebSocket` 却不复用 `api/ws.ts` 约定
- 用 hook 缓存「曲库全表」且永不失效，与 daemon 扫描结果长期不一致
- 因「旧规范」避免 `use` 前缀而改用含糊命名

---

## 真实锚点（Web）

- `apps/web/src/features/player/usePlaybackSync.ts`
- `apps/web/src/features/player/useLocalAudio.ts`
- `apps/web/src/api/useHealth.ts`
- `apps/web/src/main.tsx`（`QueryClient` 默认项）

---

## 附录：TUI「组合 helper」（非 React）

| React 概念 | TUI 等价 |
|------------|----------|
| effect 拉数 | `TuiClient` bootstrap + WS + `run.rs` 周期刷新 |
| state | `App` 字段（`src/tui/app.rs`） |
| 自定义 hooks | `lyrics` / `cover` / `keymap` / `mouse` 等模块 |

TUI 侧**不要**为了对齐 Web 而引入 React；保持 Rust 模块边界。
