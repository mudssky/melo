# 质量规范

> Melo 的代码评审、测试与 QA 门禁。

---

## 概述

质量门槛由以下部分共同保证：

1. **AGENTS.md** 的 Rust 单元测试布局规则
2. **package.json 脚本**：只读 `pnpm qa`，更重的 `pnpm verify`
3. **pre-commit**：husky → lint-staged（仅对 staged 文件跑 Biome / rumdl / rustfmt）
4. `tests/` 集成测试 + 并置的 `tests.rs` 单元测试

---

## Rust 单元测试（强制布局）

来自 `AGENTS.md`——**不要**在生产文件底部追加大块 `#[cfg(test)]` 模块。

```text
src/core/logging.rs
src/core/logging/tests.rs   # 可通过父模块访问私有项

// 在 logging.rs 中：
#[cfg(test)]
mod tests;
```

- **单元测试**（`src/**/tests.rs`）：内部逻辑 / 私有 helper
- **集成测试**（`tests/*.rs`）：公开 crate API、CLI binary、HTTP router

示例：`src/core/logging/tests.rs`、`src/core/config/paths/tests.rs`、`tests/api_server.rs`、`tests/cli_remote.rs`。

---

## TypeScript / Node 工具测试

- Vitest 位于 `tests/dev-cli/*.test.ts`
- 覆盖全局 CLI 安装/链接脚本与 OpenAPI 相关 package scripts
- 跨平台断言优先注入 `platform` / `spawnSyncImpl` / `env`
- 当实现使用宿主 `path` 时，用宿主 `path.delimiter` / `path.resolve` 断言（不要在 macOS 上因 Windows 路径字面量硬失败）

---

## QA 命令（现状）

| 脚本 | 含义 |
|------|------|
| `pnpm format:ts:check` / `pnpm format:rs:check` | 只读 format |
| `pnpm lint:ts` / `pnpm lint:rs` | 只读 lint（默认 `clippy -D warnings`，`--no-deps`） |
| `pnpm typecheck` | `tsc --noEmit` |
| `pnpm test:ts` / `pnpm test:rs` | vitest / cargo test |
| `pnpm qa:code` | 并行 `qa:ts` ∥ `qa:rs`（只读） |
| `pnpm qa` | `qa:code` + `docs:api:check`（契约门禁） |
| `pnpm verify` | 等同 `pnpm qa` |
| `pnpm lint:rs:ci` / `lint:rs:full` | 更重的 clippy 变体 |

本地自动修复用 `format:*` / `lint:*:fix`——**不要**放进 `qa`。

OpenAPI：

- 导出：`pnpm docs:api` → `src/bin/export_openapi.rs`
- 漂移检查：`pnpm docs:api:check`
- 契约文件入库：`docs/openapi/melo.openapi.json`
- **改 HTTP 路由/handler/DTO 后必须** `pnpm docs:api` 再提交；`pnpm qa` 会跑 `docs:api:check` 拦截漂移

---

## 已观察到的代码标准

- 公共 / 复杂函数：中文文档注释，含 **参数 / 返回值** 段（AGENTS 规则）
- 类型化错误优先 `thiserror`（core 目前较薄，扩展时要克制）
- 新增 HTTP 端点应在 `src/api/docs.rs`（utoipa）中文档化
- 跨平台测试：默认套件避免仅 Windows 成立的路径假设

---

## 禁止 / 不鼓励的模式

| 模式 | 原因 |
|------|------|
| 只在巨大模块 EOF 写单元测试 | 违反 AGENTS 布局，污染 git 历史 |
| 会写文件的 `qa`（`biome --write`、无 check 的 `cargo fmt`） | 破坏只读门禁契约 |
| 新 `/api/*` 不走响应壳 | 破坏 CLI/TUI 客户端 |
| 忽略 macOS 上 `libmpv` 链接需求 | 未装 Homebrew mpv + `.cargo/config.toml` rustflags 时 `cargo test` 链接失败 |
| 测试失败后残留 daemon 进程 | 端口冲突 / 套件挂起 |

---

## pre-commit 范围

`lint-staged.config.mjs`：

- staged 的 JS/TS/JSON/CSS → Biome
- staged 的 Markdown → `rumdl fmt`
- staged 的 `.rs` → 仅 `rustfmt`
- 显式忽略：`.agents`、`.trellis`、`.pi`、`.omp`、`target` 等

pre-commit **不**跑 clippy / typecheck / tests（留给 `pnpm qa`）。

---

## 真实锚点

- `AGENTS.md`
- `package.json` scripts
- `lint-staged.config.mjs`
- `.cargo/config.toml`（Homebrew lib 搜索路径）
- `src/bin/export_openapi.rs`
- `tests/dev-cli/`
