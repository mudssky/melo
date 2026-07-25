# Database Guidelines

> SQLite + SeaORM conventions as implemented in Melo.

---

## Overview

| Topic | Actual choice |
|-------|----------------|
| Engine | SQLite (file path from config) |
| ORM | SeaORM `1.1` with `sqlx-sqlite` runtime |
| Connection | `src/core/db/connection.rs` → `sqlite://{path}?mode=rwc` |
| Bootstrap | `DatabaseBootstrap` ensures parent dir + migrations before services use DB |
| Entities | Hand-written SeaORM models under `src/core/db/entities/` (not sea-orm-cli codegen in-tree) |
| Migrations | Hand-written Rust migrations under `src/core/db/migrations/` |

Config path resolution lives in `src/core/config/paths.rs` / `Settings.database.path`.

---

## Query Patterns

- **Repository style** in domain packages, e.g. `src/domain/library/repository.rs`:
  - open connection via core helpers
  - use `Entity::find` / `ActiveModel` insert/update
  - map failures into `MeloError::Message(...)`
- **Services** compose repositories + settings (e.g. `src/domain/playlist/service.rs`).
- Prefer **async SeaORM APIs** with Tokio (daemon/app already multi-thread).
- Shared timestamp helper: `src/core/db/mod.rs` → `now_text()` (Unix seconds as string) for text columns.

### Naming (current tables)

Examples from initial migration:

- Tables: `artists`, `albums`, `songs`, `playlists`, `playlist_entries`, `artwork_refs`, `player_sessions`, `player_session_items`
- Indexes: `idx_*` (e.g. `idx_player_session_items_session_position`)
- Entity files: snake_case module names matching tables (`src/core/db/entities/songs.rs`)

---

## Migrations

### Layout

```text
src/core/db/
├── migrator.rs                 # MigratorTrait + ordered list
├── bootstrap.rs                # create_dir + connect + Migrator::up
└── migrations/
    ├── mod.rs
    ├── m20260410_000001_initial.rs
    ├── m20260410_000002_player_session.rs
    └── m20260411_000003_ephemeral_playlists.rs
```

### Rules observed in code

1. **Filename + module name** use `mYYYYMMDD_NNNNNN_slug` style.
2. Register every migration in `src/core/db/migrator.rs` in apply order.
3. **Daemon start path** must call bootstrap before services touch DB (`DatabaseBootstrap::init` / `prepare_runtime_database` in `src/core/db/bootstrap.rs`).
4. Migrations are **imperative SeaORM migration Rust**, not external SQL files.
5. Integration coverage: `tests/db_bootstrap.rs` checks tables/columns after bootstrap.

### How to add a migration

1. Add `src/core/db/migrations/mYYYYMMDD_NNNNNN_name.rs`
2. Export in `migrations/mod.rs`
3. Append to migrator list
4. Update entities if schema changes
5. Add/adjust `tests/db_bootstrap.rs` or domain tests

---

## Transactions

No project-wide transaction helper is standardized yet. Current code typically issues sequential SeaORM operations. When multi-step writes must be atomic, use SeaORM transaction APIs at the repository/service boundary and keep handlers free of transaction details.

---

## Anti-patterns

- Connecting to SQLite ad-hoc outside `core::db::connection`
- Skipping bootstrap on new daemon entrypoints (causes `unable to open database file`)
- Encoding Windows-only invalid path characters in tests (`<>` is valid on macOS APFS) — use “file-as-parent-dir” unusable paths instead (`tests/cli_remote.rs`)

---

## Real anchors

- `src/core/db/bootstrap.rs`
- `src/core/db/migrator.rs`
- `src/core/db/entities/`
- `src/core/db/migrations/m20260410_000001_initial.rs`
- `tests/db_bootstrap.rs`
