# Hook 规范

> Melo 没有 React hooks。本指南把该意图映射到 **TUI/CLI 组合式 helper**。

---

## 概述

| React 概念 | Melo 等价物 |
|------------|-------------|
| `useEffect` 拉数 | `TuiClient` bootstrap + WS 流 + `src/tui/run.rs` 中约 750ms 的 home 刷新 |
| `useState` | `App` 字段（`src/tui/app.rs`） |
| `useRef` 可变计时器 | `playback_clock`、click tracker、pending 动作结构体 |
| 自定义 hooks | `src/tui/` 下的小模块（`lyrics`、`cover`、`keymap`、`mouse`） |

Node 测试可能使用 Vitest，但产品 UI 不是 React。

---

## 命名 / 模块模式

- 功能模块：短名词文件（`lyrics.rs`、`cover.rs`、`playback_clock.rs`）
- 逻辑非平凡时并置单元测试：`src/tui/<feature>/tests.rs`
- 避免 `useX` 命名——会暗示 React，误导 agent

---

## 应保持模块化的模式

1. **PlaybackClock** — 在 runtime snapshot 之间外推进度（`src/tui/playback_clock.rs`）
2. **LyricFollowState** — 跟随当前歌词行（`src/tui/lyrics.rs`）
3. **Keymap 解析** — 多键序列与超时（`src/tui/keymap.rs`）
4. **ClickTracker** — 鼠标意图（`src/tui/mouse.rs`）

新增类似行为时，优先独立模块 + 测试，而不是继续膨胀 `App`。

---

## CLI 侧可复用 helper

- `ApiClient`（`src/cli/client.rs`）— CLI 与 TUI 共享 HTTP
- `observe` 辅助 — daemon 离线时的友好提示，避免 dump 传输错误

---

## 反模式

- 为了「补全 frontend 规范」而引入 React hooks 包
- 把本该独立模块的大型状态机堆进 `run.rs`
- 在绘制代码里拉数

---

## 真实锚点

- `src/tui/playback_clock.rs`
- `src/tui/lyrics.rs`
- `src/tui/keymap.rs`
- `src/cli/client.rs`
