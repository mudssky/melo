# Directory Structure (UI / Client)

> Melo has **no web SPA**. “Frontend” here means **TUI + CLI clients** of the daemon.

---

## Overview

| Surface | Path | Stack |
|---------|------|-------|
| Terminal UI | `src/tui/` | ratatui + crossterm |
| CLI | `src/cli/` | clap + reqwest `ApiClient` |
| Dev wrapper (Node) | `bin/melo-dev.cjs`, `scripts/dev-cli/` | not product UI |
| Web React/Vue/Next | — | **not present** |

`package.json` has no react/next/vue runtime dependencies. `tsconfig.json` may still list `jsx: react-jsx` as a template leftover; there is no product `.tsx` UI tree.

---

## TUI layout

```text
src/tui/
├── mod.rs
├── app.rs              # App state machine (views, focus, pending actions)
├── run.rs              # terminal lifecycle + event loop
├── client.rs           # HTTP bootstrap + dual WebSocket subscriptions
├── ws_client.rs        # minimal tokio-tungstenite helper
├── event.rs            # Action / Intent
├── keymap.rs           # configurable key sequences
├── mouse.rs            # click tracking
├── viewports.rs        # list scroll windows
├── playback_clock.rs   # local progress extrapolation
├── lyrics.rs / cover.rs / theme.rs
└── ui/                 # pure render helpers
    ├── layout.rs
    ├── playlist.rs / sidebar.rs / content.rs
    ├── details.rs / playbar.rs / popup.rs
    └── mod.rs
```

## CLI layout

```text
src/cli/
├── args.rs             # clap derive tree
├── dispatch.rs         # default launch / clap / direct-open
├── global_flags.rs     # verbose/log flags before clap
├── run.rs              # main command dispatch
├── client.rs           # shared HTTP API client (also used by TUI)
├── launch.rs           # bare `melo` launch policy
├── daemon.rs           # daemon management commands
└── observe.rs          # read-only friendly status helpers
```

## Node tooling (not UI)

```text
bin/melo-dev.cjs
scripts/dev-cli/install-dev.cjs
scripts/dev-cli/link-dev.cjs
scripts/api-docs/check-openapi.cjs
tests/dev-cli/*.test.ts
```

---

## Organization rules

1. **Rendering stays in `src/tui/ui/`** — pure functions/widgets; keep IO in `run` / `client`.
2. **State lives in `App` (`app.rs`)** — views, focus, viewports, pending playlist play.
3. **Daemon is source of truth** — TUI/CLI do not own the library DB.
4. **New interactive views** extend `ActiveView` / focus enums and ui layout, not a separate frontend package.

---

## Real anchors

- `src/tui/app.rs`, `src/tui/run.rs`, `src/tui/ui/`
- `src/cli/run.rs`, `src/cli/client.rs`
- `package.json` (no UI framework deps)
