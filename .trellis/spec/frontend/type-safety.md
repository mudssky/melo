# Type Safety

> Types across Rust UI/clients and the thin TypeScript tooling layer.

---

## Overview

| Layer | Language | Type strategy |
|-------|----------|---------------|
| Product UI/CLI/daemon | Rust | strong static types, Serde DTOs, utoipa schemas |
| Dev tooling | TypeScript (NodeNext) | strict `tsconfig.json`, Vitest tests |
| Config | TOML → typed `Settings` | `src/core/config/settings.rs` |

---

## Rust conventions (UI-facing)

- Shared snapshots live in `src/core/model/` (e.g. `PlayerSnapshot`, TUI browser snapshots) and are reused by API + TUI.
- API envelope is generic `ApiResponse<T>` with utoipa `ToSchema` (`src/api/response.rs`).
- Prefer enums for UI modes (`ActiveView`, `FocusArea`, playback mode) over stringly UI state.
- Public functions: document 参数/返回值 in Chinese per `AGENTS.md`.

### Serialization boundary

- HTTP JSON via Serde
- OpenAPI generated from rust types (`src/api/docs.rs` → `export_openapi`)
- Avoid hand-maintaining parallel TS types for product API (no product TS client)

---

## TypeScript conventions (tooling only)

From `tsconfig.json` (actual flags):

- `strict: true`
- `noUncheckedIndexedAccess: true`
- `exactOptionalPropertyTypes: true`
- `module` / `moduleResolution`: NodeNext
- `types: ["node"]`

Scripts use `.cjs` with injectable options for tests (`platform`, `spawnSyncImpl`, …). Test files: `tests/dev-cli/*.test.ts`.

Do **not** expand TS into a second application layer without an explicit decision.

---

## Cross-platform typing pitfalls

- `PathBuf::is_absolute` is host-specific — tests must build host absolute paths (`src/core/config/paths/tests.rs`).
- Node `path.join` / `path.delimiter` are host-specific — tests should assert with host semantics when code uses host `path`.

---

## Anti-patterns

- `any` in new TS tooling without boundary justification
- Duplicating API models in ad-hoc TS interfaces
- Using `unwrap()` in new API handlers for expected domain errors (map to `ApiError`)

---

## Real anchors

- `src/core/model/`
- `src/api/response.rs`, `src/api/docs.rs`
- `tsconfig.json`
- `tests/dev-cli/package-json.test.ts`
- `src/core/config/paths/tests.rs`
