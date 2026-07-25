# Quality Guidelines (UI / Client / Tooling)

> Quality bar for TUI, CLI, and Node helper scripts.

---

## Overview

UI quality is mostly enforced by **Rust tests + manual terminal use**. Tooling quality uses **Vitest + Biome + tsc**.

---

## Testing

### TUI / CLI (Rust)

- Unit tests co-located: e.g. `src/tui/keymap/tests.rs`, `src/tui/viewports` patterns, `src/cli/*/tests.rs`
- Integration: `tests/cli_remote.rs`, `tests/tui_*.rs`, `tests/api_server.rs`
- When testing daemon prepare failures, use **cross-platform unusable paths** (file used as parent directory), not Windows-only `<>` characters
- Kill leftover `target/debug/melo` processes if a suite hangs on ports

### Node tooling

- `pnpm test:ts` / `pnpm test:dev-cli`
- Prefer dependency injection over mocking entire filesystems when possible

---

## Linting / formatting

| Area | Tool |
|------|------|
| TS/JS/JSON | Biome (`format:ts*`, `lint:ts*`) |
| Rust | rustfmt + clippy (`format:rs*`, `lint:rs*`) |
| Markdown | rumdl via lint-staged |
| Types | `pnpm typecheck` |

`pnpm qa` is read-only; `pnpm verify` adds OpenAPI drift check.

---

## Accessibility / UX notes (TUI)

- Keyboard-first: configurable keymap (`src/tui/keymap.rs`, settings)
- Mouse supported via `mouse.rs` but not required
- No browser a11y tree — focus on clear focus areas, visible selection, and non-blocking status text
- Alternate screen + restore on exit (`src/tui/run.rs`)

---

## Performance hygiene

- Avoid full library re-fetch on every keypress; use WS + periodic home refresh
- Local `playback_clock` reduces progress chatter
- Do not log per-frame draw noise

---

## Forbidden

- Adding React Testing Library for a non-existent React tree
- Blocking the TUI draw loop on long synchronous library scans (scans belong in daemon runtime tasks)
- Committing without `pnpm qa` when TS/Rust sources changed (`AGENTS.md`)

---

## Real anchors

- `src/tui/run.rs`
- `tests/cli_remote.rs`
- `tests/dev-cli/`
- `package.json` (`qa`, `verify`)
- `AGENTS.md`
