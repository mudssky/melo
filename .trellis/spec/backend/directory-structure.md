# Directory Structure

> How backend / runtime code is organized in Melo.

---

## Overview

Melo is a **single-crate Rust application** (`Cargo.toml` package `melo`, edition 2024). There is no multi-crate workspace and no React web app.

Primary layers under `src/`:

| Layer | Path | Responsibility |
|-------|------|----------------|
| Crate root | `src/lib.rs`, `src/main.rs` | Module exports; CLI entry + tracing init |
| Core | `src/core/` | Config, SQLite/DB, shared models, logging, `MeloError` |
| Domain | `src/domain/` | Business services: library / playlist / open / player |
| API | `src/api/` | Axum handlers, `ApiResponse` envelope, OpenAPI |
| Daemon | `src/daemon/` | Process lifecycle, `AppState`, HTTP router, registry |
| CLI | `src/cli/` | clap args, dispatch, HTTP client, daemon management |
| TUI | `src/tui/` | ratatui UI (see frontend guidelines) |
| Test support | `src/test_support.rs` | Shared harness for integration tests |
| Bins | `src/bin/` | Extra binaries (e.g. `export_openapi`) |

---

## Directory Layout

```text
src/
├── main.rs                 # prepare_args → init_tracing → cli::run
├── lib.rs                  # pub mod api/cli/core/daemon/domain/tui/test_support
├── bin/
│   └── export_openapi.rs   # OpenAPI JSON exporter for docs:api
├── core/
│   ├── config/             # Settings load + path resolution
│   ├── db/                 # connection, bootstrap, entities, migrations
│   ├── error.rs            # MeloError / MeloResult
│   ├── logging.rs          # tracing setup + StructuredLogLayer
│   ├── model/              # shared DTOs / snapshots
│   └── runtime_templates/  # scan message templates
├── domain/
│   ├── library/            # repository + lyrics + scan
│   ├── open/               # direct-open formats + service
│   ├── player/             # backends, queue, session, factory
│   └── playlist/           # playlist service + repository
├── api/                    # HTTP surface only (thin over domain)
├── daemon/                 # AppState, server router, manager, registry
├── cli/                    # user-facing commands (HTTP client of daemon)
└── tui/                    # terminal UI client of daemon
tests/                      # integration tests (public APIs)
scripts/                    # Node/Python tooling (not business runtime)
```

---

## Module Organization

### Layering rules (as the code does today)

1. **`domain` owns business rules** — e.g. `src/domain/player/service.rs`, `src/domain/library/repository.rs`.
2. **`api` is thin** — handlers map HTTP ↔ domain, wrap results in `ApiResponse` / `ApiError` (`src/api/player.rs`, `src/api/error.rs`).
3. **`daemon` wires runtime** — `AppState` constructs DB + services (`src/daemon/app.rs`); `server.rs` mounts routes.
4. **`cli` / `tui` are clients** — both use `src/cli/client.rs` (`ApiClient`) against a running daemon when possible.
5. **`core` is shared infrastructure** — no feature-specific HTTP or TUI logic.

### Adding a new feature

Typical placement for a new business capability:

1. Models / DTOs → `src/core/model/` (if shared across API/TUI)
2. Persistence → `src/core/db/entities/` + migration under `src/core/db/migrations/`
3. Logic → `src/domain/<feature>/`
4. HTTP → `src/api/<feature>.rs` + register in `src/daemon/server.rs`
5. CLI surface (optional) → `src/cli/args.rs` + dispatch in `src/cli/run.rs`
6. Tests → co-located `tests.rs` for units; `tests/*.rs` for integration

### Anti-patterns (not used / avoided)

- Putting business rules only inside Axum handlers
- Adding a second package/crate without an explicit monorepo decision
- Embedding unit tests at the bottom of large `*.rs` sources (see quality guidelines)

---

## Real anchors

- Module map: `src/lib.rs`
- Router: `src/daemon/server.rs`
- App composition: `src/daemon/app.rs`
- Domain roots: `src/domain/mod.rs`
