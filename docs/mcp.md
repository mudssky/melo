# Melo MCP Server

stdio MCP server that exposes main-path Melo controls as tools for hosts (Cursor / Claude / etc.).

**Hard rules**

- Tools map to `src/cli/tools_catalog.rs` (same names; no private MCP table).
- All calls go through `ApiClient` → daemon HTTP. No second player state machine.
- Errors return A0-style fields in tool result text: `ok`, `code`, `api_code`, `message`, `hint`.
- Descriptions include `starts_server_audio=true|false` so hosts do not steal the speaker by accident.

## Build

```bash
cargo build -q --bin melo
# binary: target/debug/melo (subcommand: melo mcp)
```

## Host config example

```json
{
  "mcpServers": {
    "melo": {
      "command": "/absolute/path/to/melo",
      "args": ["mcp"],
      "env": {
        "MELO_BASE_URL": "http://127.0.0.1:8787"
      }
    }
  }
}
```

Notes:

- Prefer an already-running daemon (`melo daemon start`). The server **does not** auto-start the daemon.
- Optional `MELO_API_TOKEN` if auth is enabled.
- Logs go to **stderr** only; stdout is reserved for MCP NDJSON frames.

## Smoke (no host)

```bash
# list tools
printf '%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"smoke","version":"0"}}}' \
  '{"jsonrpc":"2.0","method":"notifications/initialized"}' \
  '{"jsonrpc":"2.0","id":2,"method":"tools/list"}' \
  | cargo run -q --bin melo -- mcp

# with daemon: call status
printf '%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"smoke","version":"0"}}}' \
  '{"jsonrpc":"2.0","method":"notifications/initialized"}' \
  '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"melo_status","arguments":{}}}' \
  | MELO_BASE_URL=http://127.0.0.1:PORT cargo run -q --bin melo -- mcp
```

Or: `bash scripts/mcp-smoke.sh`

## Phase-1 tools (allowlist)

status, play, pause, toggle, next, prev, stop, bootstrap, track.content,  
queue.show / add / select, player.skip_next / skip_prev,  
library.scan / list / search / show / stats,  
playlist.list / load / preview,  
tasks.show / tasks.wait  

Not exposed: organize apply, db query write paths, watch long-stream (use CLI `melo watch`).
