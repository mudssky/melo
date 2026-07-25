# Logging Guidelines

> tracing-based logging as implemented in Melo.

---

## Overview

| Topic | Actual choice |
|-------|----------------|
| Library | `tracing` + `tracing-subscriber` |
| App layer | Custom `StructuredLogLayer` in `src/core/logging.rs` |
| Components | `LogComponent::Cli` / `LogComponent::Daemon` |
| Config | `Settings.logging*` in `src/core/config/settings.rs` |
| CLI overrides | `--verbose`, `--log-level`, `--no-log-prefix`, `--daemon-log-level` via `src/cli/global_flags.rs` |

Entry: `src/main.rs` selects component (daemon run → Daemon; otherwise CLI) and calls `init_tracing`.

---

## Log Levels

Configured as `LoggingLevel` in settings (defaults lean toward quieter terminal: warning-ish defaults in settings comments/tests).

Resolution order (real code in `resolve_logging_options`):

1. Explicit CLI override for the component
2. Else component-specific config (`logging.cli` / `logging.daemon`)
3. Else global `logging.level`
4. `--verbose` raises CLI effective level at least to Info

Use:

| Level | When (project practice) |
|-------|-------------------------|
| error | Command/daemon hard failures |
| warn | Recoverable degradation / fallbacks |
| info | Lifecycle milestones (daemon start, scan stages) when verbose/config allows |
| debug/trace | Deep diagnostics; prefer behind verbose or file logs |

---

## Structured Logging

### Terminal

- Optional **prefix** (`[cli]` / `[daemon]` text from settings) controlled by `prefix_enabled` / `--no-log-prefix`.
- Pretty human-oriented lines for interactive use.

### File

- Daemon can enable JSON file logs (`logging.daemon.file_enabled` + `file_path`).
- Integration expectation: JSON lines include `"component": "daemon"` (`tests/cli_remote.rs` `daemon_run_writes_json_logs_to_daemon_file`).

### Runtime context

- `RuntimeLogContext { session_id, command_id }` can be attached for correlating a CLI invocation.
- Env helpers such as `MELO_COMMAND_ID` appear around main/run paths.

---

## What to log / not log

**Do log**

- Daemon lifecycle and prepare failures (with stable excerpts for verbose CLI)
- Scan / open stage markers when verbose
- Unexpected domain mapping failures at error level

**Do not log**

- Secrets, tokens, cookie-like values (none should appear in settings dumps)
- Entire library path walks at info on every poll
- High-frequency playback tick logs at info (use debug or local clock in TUI)

---

## Init pattern

1. Parse global flags **before** full clap dispatch (`src/cli/global_flags.rs`).
2. Load settings.
3. `resolve_logging_options(settings, component, overrides)`.
4. `init_tracing(...)` once per process.

Unit coverage: `src/core/logging/tests.rs`.

---

## Real anchors

- `src/core/logging.rs`
- `src/core/logging/tests.rs`
- `src/main.rs`
- `src/cli/global_flags.rs`
- `src/core/config/settings.rs` (logging section)
- `tests/cli_remote.rs` (JSON file log assertion)
