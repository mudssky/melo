# 目录结构（UI / 客户端）

> Melo **没有** Web SPA。这里的「frontend」指 **TUI + CLI 客户端**（daemon 的客户端）。

---

## 概述

| 界面 | 路径 | 技术栈 |
|------|------|--------|
| 终端 UI | `src/tui/` | ratatui + crossterm |
| CLI | `src/cli/` | clap + reqwest `ApiClient` |
| Dev wrapper（Node） | `bin/melo-dev.cjs`、`scripts/dev-cli/` | 非产品 UI |
| Web React/Vue/Next | — | **不存在** |

`package.json` 没有 react/next/vue 运行时依赖。`tsconfig.json` 可能仍带有 `jsx: react-jsx` 模板残留；仓库没有产品级 `.tsx` UI 树。

---

## TUI 布局

```text
src/tui/
├── mod.rs
├── app.rs              # App 状态机（视图、焦点、pending 动作）
├── run.rs              # 终端生命周期 + 事件循环
├── client.rs           # HTTP bootstrap + 双 WebSocket 订阅
├── ws_client.rs        # 最小 tokio-tungstenite 封装
├── event.rs            # Action / Intent
├── keymap.rs           # 可配置按键序列
├── mouse.rs            # 点击追踪
├── viewports.rs        # 列表滚动窗口
├── playback_clock.rs   # 本地进度外推
├── lyrics.rs / cover.rs / theme.rs
└── ui/                 # 纯渲染 helper
    ├── layout.rs
    ├── playlist.rs / sidebar.rs / content.rs
    ├── details.rs / playbar.rs / popup.rs
    └── mod.rs
```

## CLI 布局

```text
src/cli/
├── args.rs             # clap derive 命令树
├── dispatch.rs         # 默认启动 / clap / direct-open
├── global_flags.rs     # verbose/log 等，先于 clap 剥离
├── run.rs              # 主命令分发
├── client.rs           # 共享 HTTP API 客户端（TUI 也用）
├── launch.rs           # 裸 `melo` 启动策略
├── daemon.rs           # daemon 管理命令
└── observe.rs          # 只读友好状态辅助
```

## Node 工具（非 UI）

```text
bin/melo-dev.cjs
scripts/dev-cli/install-dev.cjs
scripts/dev-cli/link-dev.cjs
scripts/api-docs/check-openapi.cjs
tests/dev-cli/*.test.ts
```

---

## 组织规则

1. **渲染留在 `src/tui/ui/`** — 纯函数/widget；IO 放在 `run` / `client`。
2. **状态放在 `App`（`app.rs`）** — 视图、焦点、viewport、pending 切歌等。
3. **Daemon 是真相源** — TUI/CLI 不拥有曲库 DB。
4. **新交互视图** 扩展 `ActiveView` / focus 枚举与 ui layout，而不是另起 frontend package。

---

## 真实锚点

- `src/tui/app.rs`、`src/tui/run.rs`、`src/tui/ui/`
- `src/cli/run.rs`、`src/cli/client.rs`
- `package.json`（无 UI 框架依赖）
