# 前端开发规范

> Melo 的产品客户端面：**Web SPA（`apps/web`）+ Tauri 桌面壳（`src-tauri`）**；TUI/CLI 为并列终端客户端。

---

## 概述

| 客户端 | 路径 | 技术栈 | 角色 |
|--------|------|--------|------|
| Web SPA | `apps/web`（`@melo/web`） | React 19、Vite 7、React Router 7、TanStack Query、Zustand、CSS Modules | 浏览器与桌面 WebView 共用的主 UI |
| Desktop shell | `src-tauri/` | Tauri v2 + sidecar `melo` | 托管 WebView 与本地 daemon |
| TUI | `src/tui/` | ratatui + crossterm | 终端 UI（daemon 客户端） |
| CLI | `src/cli/` | clap + `ApiClient` | 命令行控制面 |
| Dev wrapper | `bin/melo-dev.cjs`、`scripts/dev-cli/` | Node | 仅开发者体验 |

**不变量：** 曲库 / 队列 / 播放权威在 **daemon**（HTTP `/api/*` + WebSocket）。Web / TUI / CLI 都是薄客户端，不直接打开 SQLite。

这些指南描述的是**仓库现状**，不是理想 clean-room 设计。

---

## 规范索引

| 指南 | 说明 | 状态 |
|------|------|------|
| [目录结构](./directory-structure.md) | monorepo、`apps/web`、`src-tauri`、TUI/CLI | 已对齐现状 |
| [组件规范](./component-guidelines.md) | React feature/components + TUI 附录 | 已对齐现状 |
| [Hook 规范](./hook-guidelines.md) | React hooks / Query + TUI helper 附录 | 已对齐现状 |
| [状态管理](./state-management.md) | daemon 真相 + Query + Zustand + TUI App | 已对齐现状 |
| [类型安全](./type-safety.md) | Web TS + Rust DTO + 工具 TS | 已对齐现状 |
| [质量规范](./quality-guidelines.md) | Vitest/RTL、qa、desktop check、TUI 测试 | 已对齐现状 |

---

## 开发前检查清单

### 改 Web / Desktop UI 前

1. [目录结构](./directory-structure.md)
2. [状态管理](./state-management.md) — 永不绕过 daemon 所有权
3. [组件规范](./component-guidelines.md)
4. [Hook 规范](./hook-guidelines.md)
5. [类型安全](./type-safety.md) — 若改 API 类型 / envelope
6. [质量规范](./quality-guidelines.md)
7. 触及 API 契约时读后端 [错误处理](../backend/error-handling.md)
8. 共享指南：`../guides/index.md`

### 改 TUI / CLI 前

1. [目录结构](./directory-structure.md) 中 TUI/CLI 节
2. [状态管理](./state-management.md) 中 TUI 附录
3. [组件规范](./component-guidelines.md) TUI 附录（若绘制）
4. 后端 [错误处理](../backend/error-handling.md)（若改 API 客户端）

---

## 如何更新

- 优先引用 `apps/web/src`、`src-tauri`、`src/tui`、`src/cli` 的**真实路径**
- Web 与 Desktop 共用 `apps/web` 产物；Desktop 专属逻辑写在 `src-tauri` 与 frontend 目录文档的 Desktop 节
- 规范变更应随客户端架构变更同步，避免再出现「规范说没有 React、仓库已有 SPA」的漂移

---

**语言**：`.trellis/spec/` 规范正文使用**简体中文**。标识符与源码一致。团队对话：简体中文（`AGENTS.md`）。
