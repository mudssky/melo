# 前端开发规范

> Melo 的客户端面：**TUI + CLI**（没有 Web SPA）。

---

## 概述

Melo 的用户界面是：

1. **TUI** — `src/tui/`（ratatui）
2. **CLI** — `src/cli/`（clap + HTTP 客户端）
3. **Node dev wrapper** — `bin/melo-dev.cjs`、`scripts/dev-cli/`（仅开发者体验）

如果预期是 React/Next 规范：它们**不适用于**当前仓库。应记录 TUI/CLI 模式，而不是虚构 Web 技术栈。

---

## 规范索引

| 指南 | 说明 | 状态 |
|------|------|------|
| [目录结构](./directory-structure.md) | TUI/CLI/工具布局 | 已填充 |
| [组件规范](./component-guidelines.md) | ratatui 面板与 draw/state 分离 | 已填充 |
| [Hook 规范](./hook-guidelines.md) | 模块化 TUI helper（非 React） | 已填充 |
| [状态管理](./state-management.md) | daemon 为真相源 | 已填充 |
| [类型安全](./type-safety.md) | Rust DTO + 严格 TS 工具 | 已填充 |
| [质量规范](./quality-guidelines.md) | 测试、qa、TUI UX | 已填充 |

---

## 开发前检查清单

做 UI/客户端改动前：

1. [目录结构](./directory-structure.md)
2. [状态管理](./state-management.md) — 永不绕过 daemon 所有权
3. [组件规范](./component-guidelines.md) — 若绘制 TUI
4. [类型安全](./type-safety.md) — 若改 snapshot/API
5. [质量规范](./quality-guidelines.md)
6. 共享指南：`../guides/index.md`
7. 触及 API 契约时阅读后端 [错误处理](../backend/error-handling.md)

---

## 如何更新

- 优先引用 `src/tui` 与 `src/cli` 的真实路径
- 若未来引入真正的 Web UI，应拆新 package 并重写本目录指南 —— 不要假装它已经存在

---

**语言**：`.trellis/spec/` 规范正文使用**简体中文**。标识符与源码一致。团队对话：简体中文（`AGENTS.md`）。
