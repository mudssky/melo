# 组件规范

> 产品 UI 有两套**并列**组件模型：  
> **Web** = React 组件（`apps/web`）；**TUI** = ratatui 面板与绘制 helper（`src/tui`）。  
> 改能力时默认两边都要能落地（任务声明单侧除外）。

---

## 概述

| 面 | 构建块 | 位置 |
|----|--------|------|
| Web | 页面 / feature 组件 / 共享展示件 | `apps/web/src/{app,features,components}/` |
| TUI | Layout / 面板 widget / 主题 | `src/tui/ui/` + `src/tui/app.rs` 状态 |

---

## Web 组件（React）

| 类型 | 位置 | 角色 |
|------|------|------|
| 应用壳 / 路由 | `apps/web/src/app/` | `AppShell`、`AppRoutes`、`ErrorBoundary` |
| 业务 feature | `apps/web/src/features/<domain>/` | 页面与域内组件 |
| 共享展示件 | `apps/web/src/components/` | `TrackRow`、`VirtualList`、`SearchField`、`EmptyState` 等 |
| 样式 | 同目录 `*.module.css` + `styles/tokens.css` | CSS Modules |

入口：`main.tsx` 包裹 `QueryClientProvider`、`I18nProvider`、`BrowserRouter`。

### 模式

1. **Feature 边界** — 页与强相关子组件同目录，经 `index.ts` 导出；≥2 feature 复用再下沉 `components/`。
2. **展示与数据分离** — 展示靠 props；数据走 `api/*` + Query / store。
3. **长列表** — `VirtualList`（`@tanstack/react-virtual`）。
4. **样式** — CSS Modules + `tokens.css`；不擅自引入大型组件库。
5. **i18n** — `i18n/` 文案，不用组件内写死双语分支。
6. **a11y** — 关键控件可访问名；断连禁用播放控件。
7. **ErrorBoundary** — 渲染崩溃兜底；API 错误用 `ApiClientError` 文案。

### 反模式（Web）

- feature 交叉 import 内部文件
- 绕过 `api/client.ts` 手写 URL / envelope
- 把 daemon 业务规则写进 React 组件

### 锚点（Web）

- `apps/web/src/app/AppShell.tsx`、`routes.tsx`
- `apps/web/src/features/player/PlayerBar.tsx`
- `apps/web/src/components/TrackRow.tsx`、`VirtualList.tsx`

---

## TUI 组件（ratatui · 一等终端 UI）

TUI「组件」是**每帧绘制的 widget / helper**，由 `run.rs` 驱动；状态在 `App`，**不是** React 树。

| 类型 | 位置 | 角色 |
|------|------|------|
| Layout | `src/tui/ui/layout.rs` | 区域划分（`AppLayout`） |
| 面板 | `playlist.rs`、`sidebar.rs`、`content.rs`、`details.rs`、`playbar.rs`、`popup.rs` 等 | 区域 widget |
| 主题 | `src/tui/theme.rs` | 颜色 / 边框 |
| 状态驱动视图 | `src/tui/app.rs` | `ActiveView`、`FocusArea`、pending |

### 模式

1. **状态与绘制分离** — `App` 持交互与 snapshot 合并；`ui::*` 只接收状态 + `Frame`/`Rect` 绘制。
2. **视图 + 焦点枚举** — 新屏幕扩展枚举与 layout，而不是并行再造一套导航。
3. **Viewport** — 列表滚动复用 `src/tui/viewports.rs` 的 `follow_selection`。
4. **输入 → Action** — 键盘/鼠标归一为 `Action`（`event.rs`、`keymap.rs`、`mouse.rs`）；keymap 可配置。
5. **与 Web 能力对齐** — 用户可感知的新能力（播放、歌单、库浏览）优先两边都能完成；允许交互形态不同，不允许长期只剩一侧。

### 反模式（TUI）

- 在 `ui/` 里发 HTTP / 开 SQLite
- 每面板手写滚动与选中跟踪，无视 `ViewportState`
- 为「对齐 Web」引入 React 或在 TUI 进程嵌 WebView
- 绘制循环里做长时间扫描或阻塞 IO

### 锚点（TUI）

- `src/tui/app.rs`、`src/tui/run.rs`
- `src/tui/ui/`、`src/tui/viewports.rs`
- `src/tui/keymap.rs`、`src/tui/event.rs`
