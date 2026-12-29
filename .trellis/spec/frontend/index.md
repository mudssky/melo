# 前端开发规范

> Melo 的**一等产品客户端**：**Web SPA**、**Desktop（Tauri 壳）**、**TUI** 三者并列。  
> **CLI** 是一等控制面，规划/交付上**单独打包**（与仅开发用的 Node wrapper 区分）。

---

## 概述

| 客户端 | 路径 | 技术栈 | 角色 |
|--------|------|--------|------|
| Web SPA | `apps/web`（`@melo/web`） | React 19、Vite 7、Tailwind CSS 4、TanStack Query、Zustand、`openapi-fetch` | 浏览器与桌面 WebView 共用的图形 UI（构建后内嵌进单二进制） |
| Desktop shell | `src-tauri/` | Tauri v2 + sidecar `melo` | 托管 WebView 与本地/远端 daemon |
| TUI | `src/tui/` | `iocraft` + `crossterm` | **终端一等 UI**（轻量声明式终端界面） |
| CLI | `src/cli/` | clap + `ApiClient` | **一等控制面**；面向单独打包与脚本/自动化 |
| Dev wrapper | `bin/melo-dev.cjs`、`scripts/dev-cli/` | Node | 仅开发者体验，非产品分发 |

**产品姿态：**

- 改交互能力时，默认同时考虑 **Web 与 TUI**（除非任务明确只改一侧）。
- CLI 变更要保持 **可独立分发**：稳定子命令、退出码、对 daemon 的 HTTP 契约，不把 TUI 专用状态机泄漏进 CLI 公共 API。
- 源码今日仍可同属根 package `melo`；**打包边界**（CLI 单独产物）是产品约束，规范按此书写。

**不变量：** 曲库 / 队列 / 播放权威在 **daemon**（HTTP `/api/*` + WebSocket）。Web / TUI / CLI 都是薄客户端，不直接打开 SQLite。

这些指南描述的是**仓库现状 + 已定产品边界**，不是 clean-room 空想。

---

## 规范索引

| 指南 | 说明 | 状态 |
|------|------|------|
| [目录结构](./directory-structure.md) | monorepo、`apps/web`、`src-tauri`、TUI、CLI 打包边界 | 已对齐 |
| [组件规范](./component-guidelines.md) | Web React 组件 **与** TUI `iocraft` 组件（并列两章） | 已对齐 |
| [Hook 规范](./hook-guidelines.md) | Web hooks/Query **与** TUI 组合模块（并列两章） | 已对齐 |
| [状态管理](./state-management.md) | daemon 真相 + Web 缓存 + TUI `App` + CLI | 已对齐 |
| [类型安全](./type-safety.md) | Web TS + Rust DTO（TUI/CLI 共用契约） | 已对齐 |
| [质量规范](./quality-guidelines.md) | Web 测试门禁 + TUI/CLI Rust 测试 + desktop check | 已对齐 |

---

## 开发前检查清单

### 改 Web / Desktop UI 前

1. [目录结构](./directory-structure.md)
2. [状态管理](./state-management.md) — 永不绕过 daemon 所有权
3. [组件规范](./component-guidelines.md) — Web 章
4. [Hook 规范](./hook-guidelines.md) — Web 章
5. [类型安全](./type-safety.md) — 若改 API 类型 / envelope
6. [质量规范](./quality-guidelines.md)
7. 触及 API 契约时读后端 [错误处理](../backend/error-handling.md)
8. 共享指南：`../guides/index.md`
9. **若能力对终端用户同样暴露**：对照 TUI 章，避免只做 Web

### 改 TUI 前

1. [目录结构](./directory-structure.md) — TUI 节
2. [状态管理](./state-management.md) — TUI 章
3. [组件规范](./component-guidelines.md) — TUI 章
4. [Hook 规范](./hook-guidelines.md) — TUI 组合模块章
5. [质量规范](./quality-guidelines.md) — TUI/CLI 测试
6. 后端 [错误处理](../backend/error-handling.md)（若改 `ApiClient` / snapshot）
7. **若能力对图形用户同样暴露**：对照 Web 章，避免只做 TUI

### 改 CLI 前

1. [目录结构](./directory-structure.md) — CLI 节与单独打包约束
2. [状态管理](./state-management.md) — CLI 节
3. 后端 [错误处理](../backend/error-handling.md) 与 [质量规范](../backend/quality-guidelines.md)
4. 保持与 TUI 共享的 `src/cli/client.rs` 契约稳定，便于单独打包

---

## 如何更新

- 优先引用 `apps/web/src`、`src-tauri`、`src/tui`、`src/cli` 的**真实路径**
- Web 与 Desktop 共用 `apps/web` 产物；TUI 留在 melo crate 的 `src/tui`
- CLI 单独打包策略变更时，同步更新本 index 与 directory 中的分发说明
- 禁止再把 TUI 写成「附录 / 次要 demo」

---

**语言**：`.trellis/spec/` 规范正文使用**简体中文**。标识符与源码一致。团队对话：简体中文（`AGENTS.md`）。
