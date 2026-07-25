# Quality Guidelines

> Code review, testing, and QA gates for Melo.

---

## Overview

Melo quality bar is enforced by:

1. **AGENTS.md** Rust unit-test layout rules
2. **package.json scripts**: only-read `pnpm qa`, heavier `pnpm verify`
3. **pre-commit**: husky → lint-staged (Biome / rumdl / rustfmt on staged files only)
4. Integration tests under `tests/` + unit tests co-located as `tests.rs`

---

## Rust unit tests (mandatory layout)

From `AGENTS.md` — do **not** append large `#[cfg(test)]` modules at the bottom of production files.

```text
src/core/logging.rs
src/core/logging/tests.rs   # units that can touch private items via parent module

// in logging.rs:
#[cfg(test)]
mod tests;
```

- **Unit** (`src/**/tests.rs`): internal logic / private helpers
- **Integration** (`tests/*.rs`): public crate API, CLI bins, HTTP router

Examples: `src/core/logging/tests.rs`, `src/core/config/paths/tests.rs`, `tests/api_server.rs`, `tests/cli_remote.rs`.

---

## TypeScript / Node tooling tests

- Vitest under `tests/dev-cli/*.test.ts`
- Cover scripts that install/link the global CLI and OpenAPI package scripts
- Prefer injectable `platform` / `spawnSyncImpl` / `env` for cross-platform assertions
- Assert with host `path.delimiter` / `path.resolve` when implementation uses host `path` (do not hard-fail macOS CI on Windows path literals)

---

## QA commands (actual)

| Script | Meaning |
|--------|---------|
| `pnpm format:ts:check` / `pnpm format:rs:check` | read-only format |
| `pnpm lint:ts` / `pnpm lint:rs` | read-only lint (`clippy -D warnings`, no deps by default) |
| `pnpm typecheck` | `tsc --noEmit` |
| `pnpm test:ts` / `pnpm test:rs` | vitest / cargo test |
| `pnpm qa` | parallel `qa:ts` ∥ `qa:rs` (read-only) |
| `pnpm verify` | `qa` + `docs:api:check` |
| `pnpm lint:rs:ci` / `lint:rs:full` | heavier clippy variants |

Write fixes locally with `format:*` / `lint:*:fix` — **not** inside `qa`.

OpenAPI:

- Export: `pnpm docs:api` → `src/bin/export_openapi.rs`
- Drift check: `pnpm docs:api:check`
- Contract file tracked: `docs/openapi/melo.openapi.json`

---

## Code standards observed

- Public / complex functions: Chinese doc comments with **参数 / 返回值** sections (project AGENTS rule)
- Prefer `thiserror` for typed errors (core currently thin; extend carefully)
- HTTP endpoints documented in `src/api/docs.rs` (utoipa) when added
- Cross-platform tests: avoid Windows-only path assumptions in default suite

---

## Forbidden / discouraged patterns

| Pattern | Why |
|---------|-----|
| Unit tests only at EOF of huge modules | Breaks AGENTS layout + noisy git history |
| `qa` that writes files (`biome --write`, `cargo fmt` without check) | Breaks read-only gate contract |
| Shipping new `/api/*` without envelope | Breaks CLI/TUI clients |
| Ignoring `libmpv` link needs on macOS | `cargo test` fails to link without Homebrew mpv + `.cargo/config.toml` rustflags |
| Leaving daemon processes running after failed tests | Port conflicts / hung suite |

---

## Pre-commit scope

`lint-staged.config.mjs`:

- Biome on staged JS/TS/JSON/CSS
- `rumdl fmt` on staged Markdown
- `rustfmt` on staged `.rs` only
- Explicit ignores: `.agents`, `.trellis`, `.pi`, `.omp`, `target`, …

No clippy/typecheck/tests in pre-commit (those belong to `pnpm qa`).

---

## Real anchors

- `AGENTS.md`
- `package.json` scripts
- `lint-staged.config.mjs`
- `.cargo/config.toml` (Homebrew lib search)
- `src/bin/export_openapi.rs`
- `tests/dev-cli/`
