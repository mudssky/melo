# 质量规范（UI / 客户端 / 工具）

> **Web / TUI / CLI / Desktop 都是一等交付面**，质量门禁不可互相替代。  
> Web：Vitest + Testing Library + Biome + tsc；TUI/CLI：Rust 测试 + 真机/脚本；Desktop：`src-tauri` check + 冒烟。

---

## 概述

| 区域 | 质量手段 | 备注 |
|------|----------|------|
| `@melo/web` | filter `test` / `typecheck`；RTL + jsdom | 图形 UI |
| TUI | `src/tui/**/tests.rs`、`tests/tui_*.rs`、真机终端 | **一等**；不因有 Web 而跳过 |
| CLI | `src/cli/**/tests.rs`、`tests/cli_*.rs` | **单独打包**后仍须保持契约测试 |
| 根 TS 工具 | vitest `tests/dev-cli`、Biome | 非产品 CLI |
| melo 总 Rust | `cargo test`、clippy、rustfmt | 含 daemon |
| Desktop | `pnpm desktop:check`；`desktop:dev` 冒烟 | 壳 + sidecar |
| 总门禁 | `pnpm qa`；`pnpm verify` = qa + OpenAPI | 提交前 |

---

## 测试

### Web（`apps/web`）

- 框架：Vitest + **Testing Library** + `jsdom`（`vite.config.ts` / `src/test/setup.ts`）。
- 测用户可见行为与关键交互：渲染壳、aria、seek 松手发 POST、断连禁用控件、i18n 切换、连接表单持久化等。
- 示例：
  - `apps/web/src/app/AppShell.test.tsx`
  - `apps/web/src/features/settings/SettingsPage.test.tsx`
  - `apps/web/src/features/playlists/playlists.test.tsx`
  - `apps/web/src/features/library/library.test.tsx`
  - `apps/web/src/features/player/player.helpers.test.ts`
- 优先 mock `fetch` / API，而不是起真实 daemon（单元/组件级）。
- 不测纯 CSS 布局像素；测业务逻辑与关键契约。

### TUI / CLI（Rust · 一等）

- 并置单元测试：`src/tui/**/tests.rs`、`src/cli/**/tests.rs`（布局见 `AGENTS.md`）
- 集成：`tests/cli_remote.rs`、`tests/tui_*.rs`、`tests/api_server.rs` 等
- **TUI**：keymap、viewport、snapshot apply、非绘制纯逻辑优先单测；绘制可依赖集成/手工
- **CLI**：子命令解析、对 daemon 的客户端行为、友好错误路径；保持**无 TUI 依赖**以便单独打包
- 路径类失败用例使用跨平台不可用路径
- 端口挂起时清理残留 `melo` 进程

### Node 工具

- `pnpm test:ts` / `pnpm test:dev-cli`
- 可注入依赖时优先注入

---

## Lint / 格式 / 类型

| 区域 | 工具 |
|------|------|
| TS/JS/CSS/JSON（含 apps/web） | Biome（`format:ts*`、`lint:ts*`） |
| Web 类型 | `pnpm --filter @melo/web typecheck`（根 `typecheck` 已串联） |
| Rust（melo） | rustfmt + clippy |
| Desktop crate | `pnpm desktop:check` |
| Markdown | lint-staged 中 rumdl |

`pnpm qa` 只读聚合；提交前按 `AGENTS.md` 执行。

---

## 无障碍 / UX

### Web

- 控件可访问名、键盘可操作的关键路径
- 连接失败时明确禁用危险操作（播放控制）
- i18n 默认支持 en / zh-CN

### TUI

- 键盘优先、可配置 keymap
- 鼠标可选；alternate screen 退出恢复

---

## 性能卫生

### Web

- 长列表用虚拟列表（`VirtualList`）
- 避免 focus 窗口就全量 refetch（Query 默认已关 `refetchOnWindowFocus`）
- WS 优先；轮询作降级并在 store 标记 `transport`

### TUI

- 避免每次按键全量重拉曲库
- 本地 `playback_clock` 减少进度刷屏

---

## Desktop 冒烟（手工 / 脚本）

1. `pnpm desktop:prepare`
2. `pnpm desktop:dev` — WebView + sidecar 起来，默认 `38123`
3. 端口占用时先停已有 daemon（见 `src-tauri/README.md`）

---

## 反模式

- 改了 `apps/web` 却只跑根工具测试、不跑 `web:test` / filter test
- 用「没有 React」当借口跳过组件测试（历史规范已废止）
- 在 TUI 绘制循环里做长时间同步扫描
- 改 TS/Rust 源码不跑 `pnpm qa` 就提交

---

## 真实锚点

- `apps/web/package.json`、`apps/web/vite.config.ts`
- `apps/web/src/app/AppShell.test.tsx`
- `package.json`（`qa`、`web:*`、`desktop:*`）
- `src-tauri/README.md`
- `AGENTS.md`
