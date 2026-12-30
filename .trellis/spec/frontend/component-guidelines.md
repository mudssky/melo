# 组件规范

> 产品 UI 有两套**并列**组件模型：  
> **Web** = React 组件（`apps/web`）；**TUI** = `iocraft` 声明式终端组件（`src/tui`）。  
> 改能力时默认两边都要能落地（任务声明单侧除外）。

---

## 概述

| 面 | 构建块 | 位置 |
|----|--------|------|
| Web | 页面 / feature 组件 / 共享展示件 | `apps/web/src/{app,features,components}/` |
| TUI | 声明式终端组件 / 状态归约 | `src/tui/app.rs` + `src/tui/state.rs` |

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
8. **动效与虚拟滚动** — 根部统一通过 `AppMotionProvider`（`MotionConfig` + `LazyMotion features={domLayout}`）与 `skinStore.motionMode` 双轨控制减弱动效；新增抽屉、居中弹窗、浮窗与分段滑块统一复用 `apps/web/src/components/MotionPrimitives.tsx`（`DrawerShell` / `ModalShell` / `PopoverShell` / `MotionTabIndicator`）与 `m.*`，避免手写 `if (!open) return null` 硬切或跳过首次懒加载入场过渡。

### 反模式（Web）

- feature 交叉 import 内部文件
- 绕过 `api/client.ts` 手写 URL / envelope
- 把 daemon 业务规则写进 React 组件
- 在虚拟滚动行的 `transform: translateY(...)` 定位容器上叠加通用 `transition`（应改用 `transition-colors`）或 `layout` 动画，导致大曲库滚动拖影与掉帧

### 锚点（Web）

- `apps/web/src/App.tsx`、`apps/web/src/main.tsx`
- `apps/web/src/components/MotionPrimitives.tsx`
- `apps/web/src/features/player/PlayerBar.tsx`、`ImmersivePlayer.tsx`
- `apps/web/src/features/library/TrackTable.tsx`

---

## TUI 组件（`iocraft` · 轻量声明式终端 UI）

TUI 采用 **`iocraft` 声明式组件树**，由 `run.rs` 启动并接入 `crossterm` 键盘事件；状态统一收口在 `state.rs`。

| 类型 | 位置 | 角色 |
|------|------|------|
| 组件树与布局 | `src/tui/app.rs` | `iocraft` 组件定义与终端渲染 |
| 状态模型 | `src/tui/state.rs` | 列表、焦点、播放状态与动作归约 |
| 运行入口 | `src/tui/run.rs` | 启动上下文与事件循环 |
| HTTP 客户端 | `src/tui/client.rs` | 与 daemon 交互的轻量客户端 |

### 模式

1. **状态与渲染分离** — `state.rs` 负责状态归约与 snapshot 合并；`app.rs` 仅按当前状态声明式渲染。
2. **输入归一** — 键盘事件在组件事件处理中转换为明确状态更新或异步 daemon 请求。
3. **经 API 通信** — 与 Web 共享 daemon HTTP/WS 契约，不绕过服务端直连数据库。
4. **聚焦核心交互** — 保持 TUI 轻量、可维护，复杂曲库管理与视觉皮肤优先在 Web / Desktop 承载。

### 反模式（TUI）

- 在组件渲染路径里做同步阻塞 IO 或直接打开 SQLite
- 为 TUI 引入 React / WebView 或重型自定义按键配置框架
- 在绘制循环里做长时间扫描

### 锚点（TUI）

- `src/tui/app.rs`、`src/tui/state.rs`
- `src/tui/run.rs`、`src/tui/client.rs`
- `src/tui/tests.rs`
