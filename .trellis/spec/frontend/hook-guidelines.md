# Hook Guidelines

> Melo has no React hooks. This guide maps the intent to **TUI/CLI composition helpers**.

---

## Overview

| React concept | Melo equivalent |
|---------------|-----------------|
| `useEffect` data fetch | `TuiClient` bootstrap + WS streams + 750ms home refresh in `src/tui/run.rs` |
| `useState` | fields on `App` (`src/tui/app.rs`) |
| `useRef` mutable timers | `playback_clock`, click trackers, pending action structs |
| Custom hooks | small modules under `src/tui/` (`lyrics`, `cover`, `keymap`, `mouse`) |

Node tests may use Vitest, but product UI is not React.

---

## Naming / module patterns

- Feature modules: short noun files (`lyrics.rs`, `cover.rs`, `playback_clock.rs`)
- Co-located unit tests: `src/tui/<feature>/tests.rs` when logic is non-trivial
- Avoid `useX` naming — that would imply React and confuse agents

---

## Patterns that should stay modular

1. **PlaybackClock** — extrapolate progress between runtime snapshots (`src/tui/playback_clock.rs`)
2. **LyricFollowState** — follow current lyric line (`src/tui/lyrics.rs`)
3. **Keymap parser** — multi-key sequences with timeout (`src/tui/keymap.rs`)
4. **ClickTracker** — mouse intent (`src/tui/mouse.rs`)

When adding similar behavior, prefer a focused module + tests over bloating `App`.

---

## CLI-side reusable helpers

- `ApiClient` (`src/cli/client.rs`) — shared HTTP for CLI and TUI
- `observe` helpers — friendly offline hints without dumping transport errors

---

## Anti-patterns

- Adding React hooks packages “for frontend guidelines completeness”
- Polluting `run.rs` with large feature state machines that belong in modules
- Fetching in draw code

---

## Real anchors

- `src/tui/playback_clock.rs`
- `src/tui/lyrics.rs`
- `src/tui/keymap.rs`
- `src/cli/client.rs`
