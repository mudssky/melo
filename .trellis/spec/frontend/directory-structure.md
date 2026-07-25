# 目录结构（UI / 客户端）

> 产品 UI 在 **`apps/web`**；桌面壳在 **`src-tauri`**；终端客户端在 **`src/tui`** / **`src/cli`**。

---

## 概述

| 界面 | 路径 | 技术栈 |
|------|------|--------|
| Web SPA | `apps/web/` | React 19 + Vite 7 + React Router 7 |
| Desktop | `src-tauri/` | Tauri v2；WebView 加载 `apps/web`；sidecar 托管 melo daemon |
| 终端 UI | `src/tui/` | ratatui + crossterm |
| CLI | `src/cli/` | clap + reqwest `ApiClient` |
| Dev wrapper | `bin/melo-dev.cjs`、`scripts/dev-cli/` | Node，非产品 UI |

工作区：

- `pnpm-workspace.yaml` → `packages: ['apps/web']`
- 根 `package.json` 脚本：`web:*`、`desktop:*`、`qa`（含 `@melo/web` typecheck/test）
- 根 `Cargo.toml`：package **`melo`**（daemon/CLI/TUI）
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

## TUI 布局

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
└── ui/                 # 纯渲染 helper
```

## CLI 布局

```text
src/cli/
├── args.rs / dispatch.rs / global_flags.rs / run.rs
├── client.rs           # 共享 HTTP API 客户端（TUI 也用）
├── launch.rs / daemon.rs / observe.rs
```

## Node 工具（非产品 UI）

```text
bin/melo-dev.cjs
scripts/dev-cli/
scripts/api-docs/
scripts/prepare-desktop-sidecar.cjs
tests/dev-cli/*.test.ts
```

---

## 反模式

- 在仓库根再发明第二套 React 应用目录（应落在 `apps/web`）
- 在 `src-tauri` 实现业务曲库逻辑（业务在 melo daemon）
- 前端或壳进程直接打开 SQLite
- 新交互只改 TUI 却声称「产品 UI 只有终端」（Web 已是主线之一）

---

## 真实锚点（总）

- `pnpm-workspace.yaml`、`package.json`（`web:*` / `desktop:*`）
- `apps/web/`、`src-tauri/`
- `src/tui/app.rs`、`src/cli/client.rs`
