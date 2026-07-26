# 目录结构（UI / 客户端）

> **一等客户端**：`apps/web`（图形）、`src-tauri`（桌面壳）、`src/tui`（终端 UI）。  
> **一等控制面**：`src/cli`（规划单独打包）。Dev wrapper 不是产品分发面。

---

## 概述

| 界面 | 路径 | 技术栈 | 产品定位 |
|------|------|--------|----------|
| Web SPA | `apps/web/` | React 19 + Vite 7 + React Router 7 | 图形一等 UI |
| Desktop | `src-tauri/` | Tauri v2；WebView + sidecar daemon | 桌面一等分发 |
| TUI | `src/tui/` | ratatui + crossterm | **终端一等 UI** |
| CLI | `src/cli/` | clap + reqwest `ApiClient` | **控制面；单独打包** |
| Dev wrapper | `bin/melo-dev.cjs`、`scripts/dev-cli/` | Node | 仅开发者体验 |

工作区与清单：

- `pnpm-workspace.yaml` → `packages: ['apps/web']`
- 根 `package.json` 脚本：`web:*`、`desktop:*`、`qa`（含 `@melo/web` typecheck/test）
- 根 `Cargo.toml`：package **`melo`**（daemon + **TUI** + **CLI** 源码同 crate；打包可拆产物）
- `src-tauri/Cargo.toml`：**独立**桌面壳 package（非 melo domain workspace member）

---

## Web：`apps/web`

```text
apps/web/
├── package.json          # @melo/web
├── vite.config.ts        # React 插件、@ 别名、/api 代理、Tauri base
├── tsconfig.json         # strict + paths @/*
├── index.html
└── src/
    ├── main.tsx          # QueryClient + I18n + Router 入口
    ├── app/              # 壳、路由、ErrorBoundary、pages 装配
    ├── features/         # 按业务域：library / playlists / player / settings
    ├── components/       # 跨 feature 可复用展示件
    ├── api/              # HTTP/WS 客户端与 DTO 类型
    ├── stores/           # 客户端 UI/播放缓存（Zustand）
    ├── i18n/             # en / zh-CN
    ├── styles/           # global.css、tokens.css
    └── test/             # Vitest setup
```

### 组织规则（Web）

1. **业务页与域逻辑**放 `features/<domain>/`，经 `index.ts` 对外导出。
2. **跨域纯展示**放 `components/`（如 `TrackRow`、`VirtualList`、`EmptyState`）。
3. **所有 daemon 通信**走 `api/`（`client.ts` envelope、`ws.ts`、各资源模块），组件内不散落裸 `fetch` 拼装业务 URL（测试 mock 除外）。
4. **路由与壳**在 `app/`（`routes.tsx`、`AppShell.tsx`）。
5. **样式**：与组件同目录的 `*.module.css`；全局 token 在 `styles/`。
6. **路径别名**：`@/*` → `apps/web/src/*`（`tsconfig` + Vite `resolve.alias`）。

### 真实锚点（Web）

- 入口：`apps/web/src/main.tsx`
- 路由：`apps/web/src/app/routes.tsx`
- 播放：`apps/web/src/features/player/`、`apps/web/src/stores/playbackStore.ts`
- API：`apps/web/src/api/client.ts`

---

## Desktop：`src-tauri`

```text
src-tauri/
├── tauri.conf.json       # frontendDist=../apps/web/dist，devUrl=:5173
├── Cargo.toml
├── src/lib.rs            # sidecar 启停、daemon_base_url command
├── binaries/             # externalBin：按 host triple 的 melo 副本
├── capabilities/
└── icons/
```

### 运行约定

| 主题 | 现状 |
|------|------|
| 架构 | WebView 加载 `apps/web`；sidecar 跑 `melo daemon run` |
| 默认 daemon | `http://127.0.0.1:38123`（与 `DEFAULT_MELO_BASE_URL` 对齐） |
| 查询地址 | `invoke('daemon_base_url')`（`src-tauri/src/lib.rs`） |
| 退出 | 先 POST `/api/system/shutdown`，再 kill sidecar |
| 开发 | `pnpm desktop:prepare` → `pnpm desktop:dev` |
| 打包 | `pnpm desktop:build`；检查 `pnpm desktop:check` |
| 代理 | 一期**不在壳内**做 HTTP 反向代理；dev 可用 Vite `/api` proxy |

详见 `src-tauri/README.md`、`scripts/prepare-desktop-sidecar.cjs`。

### Vite 与 Tauri

- `vite.config.ts`：`TAURI_ENV_PLATFORM` 时 `base: './'`（asset 协议）
- `envPrefix`: `VITE_`、`TAURI_`
- dev server：`5173` + `/api` → `127.0.0.1:38123`（含 WS）

---

## TUI：`src/tui`（一等终端 UI）

TUI 是完整产品交互面：曲库浏览、播放控制、歌单、keymap、封面/歌词等均在此演进，**不是** Web 的临时替代或附录。

```text
src/tui/
├── mod.rs
├── app.rs              # App 状态机（视图、焦点、pending 动作）
├── run.rs              # 终端生命周期 + 事件循环
├── client.rs           # HTTP bootstrap + WebSocket 订阅
├── ws_client.rs
├── event.rs / keymap.rs / mouse.rs
├── viewports.rs / playback_clock.rs
├── lyrics.rs / cover.rs / theme.rs
└── ui/                 # 纯渲染 helper（状态在 App，绘制在 ui）
```

### 组织规则（TUI）

1. **渲染留在 `ui/`** — 纯 widget；IO / 订阅在 `run` / `client`。
2. **状态在 `App`** — 视图、焦点、viewport、pending 切歌等。
3. **经 `ApiClient` 谈 daemon** — 与 CLI 共享 `src/cli/client.rs` 时保持契约稳定。
4. **新屏幕**扩展 `ActiveView` / focus 与 layout，而不是另起终端框架。

---

## CLI：`src/cli`（一等控制面 · 单独打包）

CLI 服务脚本、自动化与无 TUI 场景；**产品上单独打包**（与 Desktop `.app`、可选 daemon 分发并列）。源码可暂与 melo 同 crate，但模块边界按「可拆二进制」维护：

- 公共 HTTP 客户端与子命令树保持稳定
- 避免 CLI 依赖 TUI 绘制或 crossterm 运行时
- 退出码 / 日志 / global flags 对包装脚本友好

```text
src/cli/
├── args.rs / dispatch.rs / global_flags.rs / run.rs
├── client.rs           # 共享 HTTP API 客户端（TUI 也用）
├── launch.rs / daemon.rs / observe.rs
```

> 具体 install 产物名与 CI 打包流水线若未落仓库，以任务/发布文档为准；**规范先锁定「CLI 可独立分发」约束**。

---

## Node 工具（非产品分发）

```text
bin/melo-dev.cjs
scripts/dev-cli/
scripts/api-docs/
scripts/prepare-desktop-sidecar.cjs
tests/dev-cli/*.test.ts
```

勿与产品 CLI 混淆：Node wrapper 只服务开发安装/链接。

---

## 反模式

- 在仓库根再发明第二套 React 应用目录（应落在 `apps/web`）
- 在 `src-tauri` 实现业务曲库逻辑（业务在 melo daemon）
- 前端、TUI 或壳进程直接打开 SQLite
- 把 TUI 当可抛弃原型，只在 Web 实现长期能力（或反过来只做 TUI 永久丢掉 Web）
- 让 CLI 链接 TUI/ratatui，破坏单独打包
- 用 `bin/melo-dev.cjs` 冒充产品 CLI 分发面

---

## 真实锚点（总）

- `pnpm-workspace.yaml`、`package.json`（`web:*` / `desktop:*`）
- `apps/web/`、`src-tauri/`
- `src/tui/app.rs`、`src/tui/run.rs`、`src/tui/ui/`
- `src/cli/client.rs`、`src/cli/run.rs`
