# 质量规范（UI / 客户端 / 工具）

> TUI、CLI 与 Node 辅助脚本的质量门槛。

---

## 概述

UI 质量主要靠 **Rust 测试 + 真机终端体验** 保证。工具层质量靠 **Vitest + Biome + tsc**。

---

## 测试

### TUI / CLI（Rust）

- 并置单元测试：如 `src/tui/keymap/tests.rs`、viewport 相关逻辑、`src/cli/*/tests.rs`
- 集成：`tests/cli_remote.rs`、`tests/tui_*.rs`、`tests/api_server.rs`
- 测 daemon prepare 失败时，使用**跨平台不可用路径**（文件当父目录），不要只用 Windows 的 `<>` 字符
- 若套件因端口挂起，清理残留的 `target/debug/melo` 进程

### Node 工具

- `pnpm test:ts` / `pnpm test:dev-cli`
- 能注入依赖时，优先注入，而不是整盘 mock 文件系统

---

## Lint / 格式

| 区域 | 工具 |
|------|------|
| TS/JS/JSON | Biome（`format:ts*`、`lint:ts*`） |
| Rust | rustfmt + clippy（`format:rs*`、`lint:rs*`） |
| Markdown | lint-staged 中的 rumdl |
| 类型 | `pnpm typecheck` |

`pnpm qa` 只读；`pnpm verify` 额外做 OpenAPI 漂移检查。

---

## 无障碍 / UX 说明（TUI）

- 键盘优先：可配置 keymap（`src/tui/keymap.rs`、settings）
- 支持鼠标（`mouse.rs`），但不强制
- 没有浏览器 a11y 树 —— 重点是清晰焦点区、可见选中、不阻塞的状态文案
- 使用 alternate screen，退出时恢复（`src/tui/run.rs`）

---

## 性能卫生

- 避免每次按键全量重拉曲库；用 WS + 周期 home 刷新
- 本地 `playback_clock` 减少进度刷屏
- 不要把每帧绘制噪音打进日志

---

## 禁止

- 为不存在的 React 树引入 React Testing Library
- 在 TUI 绘制循环里做长时间同步曲库扫描（扫描属于 daemon runtime 任务）
- 改了 TS/Rust 源码却不跑 `pnpm qa` 就提交（`AGENTS.md`）

---

## 真实锚点

- `src/tui/run.rs`
- `tests/cli_remote.rs`
- `tests/dev-cli/`
- `package.json`（`qa`、`verify`）
- `AGENTS.md`
