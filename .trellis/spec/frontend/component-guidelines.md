# Component Guidelines

> TUI “components” are ratatui render helpers, not React components.

---

## Overview

There is **no** React/Vue component tree. UI building blocks live under `src/tui/ui/` and are drawn from `src/tui/run.rs` each frame.

| Kind | Location | Role |
|------|----------|------|
| Layout | `src/tui/ui/layout.rs` | Split areas (`AppLayout`) |
| Panels | `playlist.rs`, `sidebar.rs`, `content.rs`, `details.rs`, `playbar.rs`, `popup.rs` | Region widgets |
| Theme | `src/tui/theme.rs` | Colors/borders |
| State-driven views | `src/tui/app.rs` | `ActiveView`, `FocusArea` |

---

## Patterns

### 1. Separate state from draw

- **State / interaction**: `App` in `app.rs` (`apply_snapshot`, pending actions, list states)
- **Draw**: `ui::*` functions take state + `Frame`/`Rect` and render widgets

### 2. View + focus enums

```rust
// src/tui/app.rs (conceptual)
enum ActiveView { Playlist, Songs }
enum FocusArea { PlaylistList, PlaylistPreview }
```

New screens should extend these enums (or a documented successor) rather than inventing parallel navigation stacks.

### 3. Viewport scrolling

List windows use `ViewportState` (`src/tui/viewports.rs`) with `follow_selection` so the selected row stays visible. Prefer reusing this over ad-hoc scroll math in each panel.

### 4. Input → Action

Keyboard/mouse are normalized to `Action` / intents (`src/tui/event.rs`, `keymap.rs`, `mouse.rs`). Key sequences can be configured via settings (`keymap::from_settings`).

---

## Props / parameters conventions

Rust, not JSX:

- Pass **borrowed snapshots** and layout `Rect`s into ui helpers
- Keep widgets free of network calls (network stays in `TuiClient` / background tasks in `run.rs`)

---

## Anti-patterns

- Calling HTTP inside `ui/*.rs` draw paths
- Duplicating daemon business rules in the TUI
- Introducing a web component library without an explicit product decision (repo is TUI-first)

---

## Real anchors

- `src/tui/ui/layout.rs`
- `src/tui/ui/playbar.rs`
- `src/tui/app.rs`
- `src/tui/viewports.rs`
- `src/tui/run.rs`
