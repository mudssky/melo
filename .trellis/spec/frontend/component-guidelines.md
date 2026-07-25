# 组件规范

> 产品 UI 组件是 **React**（`apps/web`）。TUI 的 ratatui helper 见文末附录。

---

## 概述

| 类型 | 位置 | 角色 |
|------|------|------|
| 应用壳 / 路由 | `apps/web/src/app/` | `AppShell`、`AppRoutes`、`ErrorBoundary` |
| 业务 feature | `apps/web/src/features/<domain>/` | 页面与域内组件（library / playlists / player / settings） |
| 共享展示件 | `apps/web/src/components/` | `TrackRow`、`VirtualList`、`SearchField`、`EmptyState` 等 |
| 样式 | 同目录 `*.module.css` + `styles/tokens.css` | CSS Modules；设计 token 全局 |

入口装配：`main.tsx` 包裹 `QueryClientProvider`、`I18nProvider`、`BrowserRouter`。

---

## 模式（Web）

### 1. Feature 边界

- 页面与强相关子组件放同一 feature 目录，经 `index.ts` 导出公共符号。
- 仅当 **≥2 个 feature 复用** 时再下沉到 `components/`。
- 播放条等全局壳级 UI 可由 `AppShell` 组合 `features/player`（见 `AppShell.tsx`）。

### 2. 展示与数据分离

- **展示组件**：props 驱动，少直接发请求。
- **数据**：`api/*` + React Query hooks / 调用函数；播放权威快照经 store 的 `applySnapshot`。
- 列表长数据优先 `components/VirtualList`（`@tanstack/react-virtual`），避免一次挂载海量 DOM。

### 3. 样式

- 默认 **CSS Modules**（`PlayerBar.module.css`、`AppShell.module.css`）。
- 颜色/间距等走 `styles/tokens.css`，避免魔法数散落。
- 不引入第二套 UI 框架，除非另有明确任务决策。

### 4. 国际化

- 文案走 `i18n/`（`en.json` / `zh-CN.json` + `I18nProvider`）。
- 用户可见字符串不要在组件里写死中英双语分支（locale 切换见 `LocaleSwitch`）。

### 5. 无障碍与交互基线

- 关键控件保留可访问名（测试中有 aria-label 随播放状态切换的用例）。
- 断连时禁用播放控件（`ConnectionBadge` / health 与 PlayerBar 联动）。

### 6. 错误边界

- 根级 `ErrorBoundary` 兜住渲染崩溃；业务 API 错误用 `ApiClientError` + UI 文案，不把 stack 甩给用户。

---

## 反模式（Web）

- 在 `features/X` 里 import 另一 feature 的内部文件（应走其 `index.ts` 或上提共享）
- 组件内手写完整 URL 绕过 `api/client.ts` 的 baseURL / envelope
- 为「好看」在单个 PR 引入大型组件库且无规范任务
- 把 daemon 业务规则（排序、权限、持久化）写进 React 组件

---

## 真实锚点（Web）

- `apps/web/src/app/AppShell.tsx`
- `apps/web/src/app/routes.tsx`
- `apps/web/src/features/player/PlayerBar.tsx`
- `apps/web/src/components/TrackRow.tsx`
- `apps/web/src/components/VirtualList.tsx`

---

## 附录：TUI 组件（ratatui）

TUI「组件」是渲染 helper，不是 React。

| 类型 | 位置 | 角色 |
|------|------|------|
| Layout | `src/tui/ui/layout.rs` | 区域划分 |
| 面板 | `playlist.rs`、`sidebar.rs`、`content.rs` 等 | 区域 widget |
| 主题 | `src/tui/theme.rs` | 颜色/边框 |
| 状态驱动视图 | `src/tui/app.rs` | `ActiveView`、`FocusArea` |

规则摘要：

1. **状态与绘制分离** — `App` 持状态；`ui::*` 只画。
2. **新屏幕**扩展视图/焦点枚举，而不是在 `apps/web` 之外再发明第三套 SPA。
3. **Viewport** 复用 `src/tui/viewports.rs`。
4. 输入归一为 `Action`（`event.rs` / `keymap.rs` / `mouse.rs`）。

锚点：`src/tui/ui/`、`src/tui/app.rs`、`src/tui/run.rs`。
