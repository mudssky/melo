# 状态管理

> Daemon 持有真相；TUI/CLI 只做薄客户端缓存。

---

## 概述

**真相源是 daemon 进程**，不是 TUI。

| 状态类型 | 所有者 | 传输 |
|----------|--------|------|
| 曲库 / 歌单 / 队列 / 播放器 | Daemon 服务 + SQLite | HTTP `/api/*`、WS snapshot |
| TUI 视图/焦点/viewport/pending UI | `src/tui/app.rs` 的 `App` | 仅本地 |
| CLI 一次性结果 | 进程本地 | 经 `ApiClient` 的 HTTP |
| Daemon 注册信息 | state 文件 + registry | `MELO_DAEMON_STATE_FILE` / daemon manager |

**没有** Redux/Zustand/Pinia/Recoil。

---

## 模式

### Daemon → TUI

来自 `src/tui/client.rs` + `run.rs`：

1. HTTP bootstrap / `tui_home` 拿初始 snapshot
2. WebSocket 流推送更新（如 `/api/ws/tui`、playback runtime）
3. 约 750ms 周期刷新作为兜底/轮询
4. `App::apply_snapshot` / `apply_runtime_snapshot` / `apply_playlist_browser` 合并进 UI 状态

### TUI → Daemon

用户动作经 `ApiClient` 变成 HTTP 命令（play/pause/queue/playlist play 等）。乐观 UI 有限；pending 结构（如 `PendingPlaylistPlay`）跟踪进行中的期望，直到 runtime 确认。

### CLI

- 管理类命令对接 daemon manager / HTTP
- 观察类命令在 daemon 宕机时给出友好错误（`src/cli/observe.rs`）
- 裸 `melo` 启动策略在 `src/cli/launch.rs`（保留会话 vs 打开 cwd）

---

## 放哪里

| 放在 daemon/domain | 仅放在 TUI App |
|--------------------|----------------|
| 队列、音量、模式、曲库 DB | 焦点、滚动、弹层可见性 |
| 歌单成员关系 | 本地 pending UI 确认 |
| Runtime 任务进度（扫描） | 按键序列的部分输入 |

---

## 反模式

- 不经 API 从 TUI 直接写曲库行
- 在 `src/tui/` 再开一套 SQLite 访问
- 再造全局客户端 store，却不共享 `ApiClient`

---

## 真实锚点

- `src/tui/app.rs`
- `src/tui/client.rs`
- `src/tui/run.rs`
- `src/cli/client.rs`
- `src/daemon/app.rs`（`AppState`）
- `src/core/model/tui.rs` / player snapshot
