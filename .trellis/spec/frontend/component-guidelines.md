# 组件规范

> TUI 的「组件」是 ratatui 渲染 helper，不是 React 组件。

---

## 概述

**没有** React/Vue 组件树。UI 构建块在 `src/tui/ui/`，每帧由 `src/tui/run.rs` 绘制。

| 类型 | 位置 | 角色 |
|------|------|------|
| Layout | `src/tui/ui/layout.rs` | 区域划分（`AppLayout`） |
| 面板 | `playlist.rs`、`sidebar.rs`、`content.rs`、`details.rs`、`playbar.rs`、`popup.rs` | 区域 widget |
| 主题 | `src/tui/theme.rs` | 颜色/边框 |
| 状态驱动视图 | `src/tui/app.rs` | `ActiveView`、`FocusArea` |

---

## 模式

### 1. 状态与绘制分离

- **状态 / 交互**：`app.rs` 中的 `App`（`apply_snapshot`、pending 动作、list state）
- **绘制**：`ui::*` 接收状态 + `Frame`/`Rect` 并渲染 widget

### 2. 视图 + 焦点枚举

```rust
// src/tui/app.rs（概念示意）
enum ActiveView { Playlist, Songs }
enum FocusArea { PlaylistList, PlaylistPreview }
```

新屏幕应扩展这些枚举（或文档化的后继设计），而不是另起一套导航栈。

### 3. Viewport 滚动

列表窗口使用 `ViewportState`（`src/tui/viewports.rs`）的 `follow_selection`，保证选中行可见。优先复用，避免每个面板手写滚动。

### 4. 输入 → Action

键盘/鼠标归一为 `Action` / intent（`src/tui/event.rs`、`keymap.rs`、`mouse.rs`）。按键序列可通过 settings 配置（`keymap::from_settings`）。

---

## 参数约定

这是 Rust，不是 JSX：

- 向 ui helper 传入 **借用的 snapshot** 与布局 `Rect`
- widget 内不做网络请求（网络留在 `TuiClient` / `run.rs` 后台任务）

---

## 反模式

- 在 `ui/*.rs` 绘制路径里直接打 HTTP
- 在 TUI 中复制 daemon 业务规则
- 没有明确产品决策就引入 Web 组件库（本仓库以 TUI 为主）

---

## 真实锚点

- `src/tui/ui/layout.rs`
- `src/tui/ui/playbar.rs`
- `src/tui/app.rs`
- `src/tui/viewports.rs`
- `src/tui/run.rs`
