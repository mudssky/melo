#!/usr/bin/env bash
# Melo MCP stdio smoke: initialize + tools/list (+ optional status if MELO_BASE_URL set).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

BIN="${MELO_MCP_BIN:-}"
if [[ -z "$BIN" ]]; then
  cargo build -q --bin melo-mcp
  BIN="$ROOT/target/debug/melo-mcp"
fi

TMP="$(mktemp)"
cleanup() { rm -f "$TMP"; }
trap cleanup EXIT

{
  printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"mcp-smoke","version":"0"}}}'
  printf '%s\n' '{"jsonrpc":"2.0","method":"notifications/initialized"}'
  printf '%s\n' '{"jsonrpc":"2.0","id":2,"method":"tools/list"}'
  if [[ -n "${MELO_BASE_URL:-}" ]]; then
    printf '%s\n' '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"status","arguments":{}}}'
    printf '%s\n' '{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"bootstrap","arguments":{}}}'
  fi
} | "$BIN" >"$TMP"

# 至少两行成功响应：initialize + tools/list
LINES=$(wc -l <"$TMP" | tr -d ' ')
if [[ "$LINES" -lt 2 ]]; then
  echo "mcp-smoke: expected ≥2 response lines, got $LINES" >&2
  cat "$TMP" >&2
  exit 1
fi

if ! grep -q '"name":"status"' "$TMP"; then
  echo "mcp-smoke: tools/list missing status" >&2
  cat "$TMP" >&2
  exit 1
fi

if ! grep -q '"name":"queue.select"' "$TMP"; then
  echo "mcp-smoke: tools/list missing queue.select" >&2
  cat "$TMP" >&2
  exit 1
fi

TOOL_COUNT=$(grep -o '"name":"' "$TMP" | wc -l | tr -d ' ')
if [[ "$TOOL_COUNT" -lt 5 ]]; then
  echo "mcp-smoke: expected ≥5 tool names in output, got $TOOL_COUNT" >&2
  cat "$TMP" >&2
  exit 1
fi

if [[ -n "${MELO_BASE_URL:-}" ]]; then
  if ! grep -q '"isError":false' "$TMP"; then
    echo "mcp-smoke: expected successful tools/call when MELO_BASE_URL set" >&2
    cat "$TMP" >&2
    exit 1
  fi
fi

echo "mcp-smoke: ok (lines=$LINES tools≈$TOOL_COUNT base_url=${MELO_BASE_URL:-none})"
