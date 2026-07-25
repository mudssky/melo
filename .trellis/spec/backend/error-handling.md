# Error Handling

> How Melo maps internal failures to CLI / HTTP clients.

---

## Overview

Two layers:

| Layer | Type | Location |
|-------|------|----------|
| Domain / core | `MeloError` + `MeloResult<T>` | `src/core/error.rs` |
| HTTP API | `ApiError` → `ApiResponse` envelope | `src/api/error.rs`, `src/api/response.rs` |

Today `MeloError` is intentionally thin:

```rust
// src/core/error.rs
pub enum MeloError {
    Message(String),
}
pub type MeloResult<T> = Result<T, MeloError>;
```

Most domain failures are still stringly typed. HTTP mapping special-cases known messages into stable business codes.

---

## Error Types

### Core

- **`MeloError::Message`**: catch-all; used across repository/service boundaries.
- Prefer returning `MeloResult` rather than panicking in libraries (handlers historically removed unwraps when envelope was introduced).

### HTTP

```rust
// src/api/error.rs
pub struct ApiError {
    pub status: StatusCode,
    pub code: i32,   // stable business code
    pub msg: String, // stable client-facing token/message
}
```

Constructors in real code:

- `invalid_request` → 400 / code `1001`
- `unsupported_target` → 400 / code `1302`
- `internal` → 500 / code `1599`
- Plus ad-hoc mappings in `From<MeloError>` for known messages (`unsupported_open_format`, `open_target_empty`, `queue index out of range`, …)

### Envelope

```rust
// src/api/response.rs
pub struct ApiResponse<T> {
    pub code: i32,          // 0 = success
    pub msg: String,        // "ok" on success
    pub data: Option<T>,
}
```

- Success: `ApiResponse::ok(data)` or `ok_empty()`
- Error: `ApiError` implements `IntoResponse` and still returns the same envelope shape

---

## Error Handling Patterns

1. **Domain** returns `MeloResult` / `MeloError::Message("stable_or_debug_text")`.
2. **API handlers** convert with `?` / `ApiError::from` and return `Result<Json<ApiResponse<_>>, ApiError>` style flows.
3. **CLI client** (`src/cli/client.rs`) decodes the envelope and surfaces `msg` / codes to the user.
4. **Friendly observe commands** (`src/cli/observe.rs`) hide raw transport noise when daemon is down — prefer hints like “start daemon” over `api_error` dumps (see `tests/cli_remote.rs`).

### Logging errors

- Use `tracing` events with component context (see logging guidelines).
- Do not log secrets or full user libraries paths unnecessarily in info logs.

---

## API Error Responses

Contract for clients (CLI/TUI/OpenAPI):

| Field | Success | Failure |
|-------|---------|---------|
| `code` | `0` | non-zero business code |
| `msg` | `"ok"` | stable token / message |
| `data` | `Some(T)` or `None` | typically `None` |

Coverage examples:

- `tests/api_server.rs` — envelope + codes
- `tests/cli_remote.rs` — CLI unwraps / friendly failures
- OpenAPI schemas in `src/api/docs.rs`

---

## Anti-patterns

- Returning bare Axum JSON without `ApiResponse` on new endpoints
- Using free-form English sentences as `msg` when a stable token already exists
- Growing `From<MeloError>` with fragile exact-string matches without tests (add `tests/api_server.rs` cases)

---

## Real anchors

- `src/core/error.rs`
- `src/api/error.rs`
- `src/api/response.rs`
- `src/cli/client.rs`
- `tests/api_server.rs`
