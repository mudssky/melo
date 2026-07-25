# Frontend Development Guidelines

> Client surfaces for Melo: **TUI + CLI** (no web SPA).

---

## Overview

Melo’s user interfaces are:

1. **TUI** — `src/tui/` (ratatui)
2. **CLI** — `src/cli/` (clap + HTTP client)
3. **Node dev wrappers** — `bin/melo-dev.cjs`, `scripts/dev-cli/` (developer ergonomics only)

If you expected React/Next guidelines: they do not apply to this repository today. Document TUI/CLI patterns instead of inventing a web stack.

---

## Guidelines Index

| Guide | Description | Status |
|-------|-------------|--------|
| [Directory Structure](./directory-structure.md) | TUI/CLI/tooling layout | Filled |
| [Component Guidelines](./component-guidelines.md) | ratatui panels & draw/state split | Filled |
| [Hook Guidelines](./hook-guidelines.md) | modular TUI helpers (non-React) | Filled |
| [State Management](./state-management.md) | daemon as source of truth | Filled |
| [Type Safety](./type-safety.md) | Rust DTOs + strict TS tooling | Filled |
| [Quality Guidelines](./quality-guidelines.md) | tests, qa, TUI UX | Filled |

---

## Pre-Development Checklist

Before UI/client work:

1. [Directory Structure](./directory-structure.md)
2. [State Management](./state-management.md) — never bypass daemon ownership
3. [Component Guidelines](./component-guidelines.md) — if drawing TUI
4. [Type Safety](./type-safety.md) — if changing snapshots/API
5. [Quality Guidelines](./quality-guidelines.md)
6. Shared guides: `../guides/index.md`
7. Backend [Error Handling](../backend/error-handling.md) when touching API contracts

---

## How to Update

- Prefer real paths under `src/tui` and `src/cli`
- If a real web UI is introduced later, split a new `web/` package and rewrite these guides — do not pretend it already exists

---

**Language**: Spec prose may be English or Chinese; identifiers match source. Team chat: 简体中文 (`AGENTS.md`).
