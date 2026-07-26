#!/usr/bin/env bash
# Melo HTTP 验收冒烟：health → clear → add → select → skip-next → mode → status
# 默认安静（不调用 /api/player/play）。失败 exit ≠ 0。
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/../.." && pwd)"
cd "${ROOT_DIR}"

STEP_NAME="init"

fail() {
  local msg="${1:-unknown error}"
  echo "FAIL [STEP ${STEP_NAME}] ${msg}" >&2
  exit 1
}

log_step() {
  STEP_NAME="$1"
  echo "STEP ${STEP_NAME}"
}

# 加载 fixtures.env（若存在）
if [[ -f "${SCRIPT_DIR}/fixtures.env" ]]; then
  # shellcheck disable=SC1091
  set -a
  # shellcheck source=/dev/null
  source "${SCRIPT_DIR}/fixtures.env"
  set +a
fi

BASE_URL="${MELO_BASE_URL:-http://127.0.0.1:38123}"
BASE_URL="${BASE_URL%/}"
SONG_ID="${MELO_SONG_ID:-}"
SONG_ID_2="${MELO_SONG_ID_2:-}"
SONG_PATH="${MELO_SONG_PATH:-smoke-fixture}"
SONG_PATH_2="${MELO_SONG_PATH_2:-smoke-fixture-2}"
SONG_TITLE="${MELO_SONG_TITLE:-smoke-a}"
SONG_TITLE_2="${MELO_SONG_TITLE_2:-smoke-b}"
ALLOW_REMOTE="${MELO_SMOKE_ALLOW_REMOTE:-0}"
API_TOKEN="${MELO_API_TOKEN:-}"

command -v curl >/dev/null 2>&1 || fail "curl is required"
command -v python3 >/dev/null 2>&1 || fail "python3 is required for JSON asserts"

# 安全：默认只允许 loopback
HOST="$(
  python3 - <<PY
from urllib.parse import urlparse
u = urlparse("${BASE_URL}")
print((u.hostname or "").lower())
PY
)"
case "${HOST}" in
  localhost|127.0.0.1|::1|"")
    ;;
  *)
    if [[ "${ALLOW_REMOTE}" != "1" ]]; then
      fail "refusing non-loopback host '${HOST}' (set MELO_SMOKE_ALLOW_REMOTE=1 to override)"
    fi
    echo "WARN: remote smoke allowed for host=${HOST}" >&2
    ;;
esac

[[ -n "${SONG_ID}" ]] || fail "MELO_SONG_ID is required (see scripts/acceptance/README.md)"

AUTH_ARGS=()
if [[ -n "${API_TOKEN}" ]]; then
  AUTH_ARGS=(-H "Authorization: Bearer ${API_TOKEN}")
fi

# 调用 API：将 body 写到 stdout，失败时带 HTTP 码
api() {
  local method="$1"
  local path="$2"
  local data="${3:-}"
  local url="${BASE_URL}${path}"
  local tmp
  tmp="$(mktemp)"
  local code
  if [[ -n "${data}" ]]; then
    code="$(
      curl -sS -o "${tmp}" -w '%{http_code}' \
        -X "${method}" \
        -H 'Accept: application/json' \
        -H 'Content-Type: application/json' \
        ${AUTH_ARGS[@]+"${AUTH_ARGS[@]}"} \
        --data "${data}" \
        "${url}" || true
    )"
  else
    code="$(
      curl -sS -o "${tmp}" -w '%{http_code}' \
        -X "${method}" \
        -H 'Accept: application/json' \
        ${AUTH_ARGS[@]+"${AUTH_ARGS[@]}"} \
        "${url}" || true
    )"
  fi
  local body
  body="$(cat "${tmp}")"
  rm -f "${tmp}"
  if [[ "${code}" != "200" && "${code}" != "202" ]]; then
    local summary
    summary="$(printf '%s' "${body}" | head -c 400)"
    fail "HTTP ${code} ${method} ${path} body=${summary}"
  fi
  printf '%s' "${body}"
}

# 更稳妥的断言：传 python 片段读 stdin
assert_py() {
  local body="$1"
  local py="$2"
  local hint="$3"
  if ! printf '%s' "${body}" | python3 -c "${py}"; then
    fail "${hint}"
  fi
}

# --- 剧本 ---

log_step "1-health"
BODY="$(api GET /api/system/health)"
assert_py "${BODY}" '
import json,sys
j=json.load(sys.stdin)
assert j.get("code")==0, j
d=j.get("data") or {}
assert str(d.get("status","")).lower() in ("ok","healthy","up") or len(str(d.get("status","")))>0, d
assert d.get("instance_id"), d
' "health must return code=0 and status/instance_id"

log_step "2-queue-clear"
BODY="$(api POST /api/queue/clear '{}')"
assert_py "${BODY}" '
import json,sys
j=json.load(sys.stdin)
assert j.get("code")==0, j
d=j.get("data") or {}
assert int(d.get("queue_len", -1))==0, d
' "queue clear must empty queue"

log_step "3-queue-add"
ADD_JSON="$(
  python3 - <<PY
import json
items=[{"song_id": int("${SONG_ID}"), "path": "${SONG_PATH}", "title": "${SONG_TITLE}"}]
if "${SONG_ID_2}".strip():
    items.append({"song_id": int("${SONG_ID_2}"), "path": "${SONG_PATH_2}", "title": "${SONG_TITLE_2}"})
print(json.dumps({"items": items}))
PY
)"
BODY="$(api POST /api/queue/add "${ADD_JSON}")"
assert_py "${BODY}" '
import json,sys
j=json.load(sys.stdin)
assert j.get("code")==0, j
d=j.get("data") or {}
assert int(d.get("queue_len", 0))>=1, d
' "queue add must yield queue_len>=1"

log_step "4-queue-select"
BODY="$(api POST /api/queue/select '{"index":0}')"
assert_py "${BODY}" '
import json,sys
j=json.load(sys.stdin)
assert j.get("code")==0, j
d=j.get("data") or {}
assert d.get("current_song") is not None or d.get("queue_index") is not None, d
# select 默认不出声：不要求 playing
assert str(d.get("playback_state","")).lower() != "require_playing_forbidden", d
' "select must set current without requiring playing"

if [[ -n "${SONG_ID_2}" ]]; then
  log_step "5-skip-next"
  BODY="$(api POST /api/player/skip-next '{}')"
  assert_py "${BODY}" '
import json,sys
j=json.load(sys.stdin)
assert j.get("code")==0, j
d=j.get("data") or {}
# 索引应前进或至少仍有 current
assert d.get("current_song") is not None or d.get("queue_index") is not None, d
qi=d.get("queue_index")
if qi is not None:
    assert int(qi)>=0, d
' "skip-next must advance selection without requiring playing"
else
  echo "SKIP 5-skip-next (MELO_SONG_ID_2 not set)"
fi

log_step "6-player-mode"
BODY="$(api POST /api/player/mode '{"repeat_mode":"all","shuffle_enabled":false}')"
assert_py "${BODY}" '
import json,sys
j=json.load(sys.stdin)
assert j.get("code")==0, j
d=j.get("data") or {}
assert "repeat_mode" in d, d
assert "shuffle_enabled" in d, d
assert d.get("shuffle_enabled") is False, d
' "mode must echo repeat/shuffle fields"

log_step "7-player-status"
BODY="$(api GET /api/player/status)"
assert_py "${BODY}" '
import json,sys
j=json.load(sys.stdin)
assert j.get("code")==0, j
d=j.get("data") or {}
for key in ("queue_len","repeat_mode","shuffle_enabled","playback_state","backend_name"):
    assert key in d, (key, d)
assert int(d.get("queue_len",0))>=1, d
' "status must include queue/mode/current fields"

echo "OK acceptance smoke-playback finished against ${BASE_URL}"
exit 0
