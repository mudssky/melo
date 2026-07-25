# Backend Development Guidelines

> Conventions for Melo’s Rust daemon / CLI / domain layers.

---

## Overview

Melo backend is a **single Rust crate** with layered modules (`core` / `domain` / `api` / `daemon` / `cli`). SQLite + SeaORM power persistence; Axum exposes a command-style HTTP API with a unified `code/msg/data` envelope.

These guides describe **what the repository actually does**, not aspirational clean-room design.

---

## Guidelines Index

| Guide | Description | Status |
|-------|-------------|--------|
| [Directory Structure](./directory-structure.md) | Module layout and layering | Filled |
| [Database Guidelines](./database-guidelines.md) | SeaORM, SQLite, migrations | Filled |
| [Error Handling](./error-handling.md) | MeloError + ApiResponse envelope | Filled |
| [Logging Guidelines](./logging-guidelines.md) | tracing, CLI/Daemon components | Filled |
| [Quality Guidelines](./quality-guidelines.md) | tests.rs layout, qa/verify | Filled |

---

## Pre-Development Checklist

Before implementing backend changes, read at least:

1. [Directory Structure](./directory-structure.md) — where the change belongs
2. [Error Handling](./error-handling.md) — if touching API or domain results
3. [Database Guidelines](./database-guidelines.md) — if schema/queries change
4. [Quality Guidelines](./quality-guidelines.md) — tests + `pnpm qa` / `verify`
5. Shared guides: `../guides/index.md`

Also respect root `AGENTS.md` (Chinese comments, Rust unit-test file layout, `pnpm qa` before commit).

---

## How to Fill / Update These Guidelines

1. Document **actual** patterns with real paths
2. Prefer examples from `src/` and `tests/`
3. Note anti-patterns discovered in production failures
4. Keep OpenAPI (`src/api/docs.rs`, `docs/openapi/melo.openapi.json`) in sync when HTTP contracts change

---

**Language**: Spec prose may be English or Chinese; match nearby docs. Code identifiers stay as in source. Team chat defaults to 简体中文 per `AGENTS.md`.
