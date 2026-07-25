# State Management

> Daemon-owned state + thin client caches (TUI/CLI).

---

## Overview

**Source of truth is the daemon process**, not the TUI.

| State kind | Owner | Transport |
|------------|-------|-----------|
| Library / playlists / queue / player | Daemon services + SQLite | HTTP `/api/*`, WS snapshots |
| TUI view/focus/viewport/pending UI | `App` in `src/tui/app.rs` | local only |
| CLI one-shot results | process-local | HTTP via `ApiClient` |
| Daemon registration | state file + registry | `MELO_DAEMON_STATE_FILE` / daemon manager |

There is **no** Redux/Zustand/Pinia/Recoil.

---

## Patterns

### Daemon → TUI

From `src/tui/client.rs` + `run.rs`:

1. HTTP bootstrap / `tui_home` for initial snapshot
2. WebSocket streams (e.g. `/api/ws/tui`, playback runtime) for push updates
3. Periodic refresh (~750ms) as fallback/poll
4. `App::apply_snapshot` / `apply_runtime_snapshot` / `apply_playlist_browser` merge into UI state

### TUI → Daemon

User actions become HTTP commands through `ApiClient` (play/pause/queue/playlist play, etc.). Optimistic UI is limited; pending structs (e.g. `PendingPlaylistPlay`) track in-flight expectations until runtime confirms.

### CLI

- Management commands talk to daemon manager / HTTP
- Observe commands use friendly errors when daemon is down (`src/cli/observe.rs`)
- Bare `melo` launch policy in `src/cli/launch.rs` (preserve session vs open cwd)

---

## What goes where

| Put in daemon/domain | Put in TUI App only |
|----------------------|---------------------|
| Queue, volume, mode, library DB | Focus, scroll, popup visibility |
| Playlist membership | Local pending UI confirmation |
| Runtime task progress (scan) | Key sequence partial input |

---

## Anti-patterns

- Writing library rows from the TUI without API
- Duplicating SQLite access in `src/tui/`
- Introducing a second global client store without sharing `ApiClient`

---

## Real anchors

- `src/tui/app.rs`
- `src/tui/client.rs`
- `src/tui/run.rs`
- `src/cli/client.rs`
- `src/daemon/app.rs` (`AppState`)
- `src/core/model/tui.rs` / player snapshots
