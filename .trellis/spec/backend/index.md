# 后端开发规范

> Melo Rust daemon / CLI / domain 层的约定。

---

## 概述

Melo 后端是**单个 Rust crate**，按 `core` / `domain` / `api` / `daemon` / `cli` 分层。持久化使用 SQLite + SeaORM；Axum 暴露命令型 HTTP API，统一 `code/msg/data` 响应壳。

这些指南描述的是**仓库现状**，不是理想化 clean-room 设计。

---

## 规范索引

| 指南 | 说明 | 状态 |
|------|------|------|
| [目录结构](./directory-structure.md) | 模块布局与分层 | 已填充 |
| [数据库规范](./database-guidelines.md) | SeaORM、SQLite、migration | 已填充 |
| [错误处理](./error-handling.md) | MeloError + ApiResponse 响应壳 | 已填充 |
| [日志规范](./logging-guidelines.md) | tracing、CLI/Daemon 组件 | 已填充 |
| [质量规范](./quality-guidelines.md) | tests.rs 布局、qa/verify | 已填充 |

---

## 开发前检查清单

改后端前至少阅读：

1. [目录结构](./directory-structure.md) — 改动应落在哪里
2. [错误处理](./error-handling.md) — 若触及 API 或 domain 结果
3. [数据库规范](./database-guidelines.md) — 若改 schema/查询
4. [质量规范](./quality-guidelines.md) — 测试与 `pnpm qa` / `verify`
5. 共享思考指南：`../guides/index.md`

同时遵守根目录 `AGENTS.md`（中文注释、Rust 单元测试文件布局、提交前 `pnpm qa`）。

---

## 如何更新这些指南

1. 用真实路径记录**实际**模式
2. 优先引用 `src/` 与 `tests/` 中的例子
3. 记录生产故障中发现的反模式
4. HTTP 契约变化时同步 OpenAPI（`src/api/docs.rs`、`docs/openapi/melo.openapi.json`）

---

**语言**：`.trellis/spec/` 规范正文使用**简体中文**。代码标识符、命令、路径、字段名保持与源码一致。团队对话默认简体中文（见 `AGENTS.md`）。
