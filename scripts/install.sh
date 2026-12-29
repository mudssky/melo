#!/usr/bin/env bash
# Melo 跨平台幂等一键安装脚本（Linux amd64/arm64 + macOS arm64）
# 一次安装 `melo`（内嵌 WebUI / daemon / TUI）与 `melo-mcp`（stdio MCP 桥接）。
#
# 用法示例：
#   curl -fsSL https://raw.githubusercontent.com/mudssky/melo/master/scripts/install.sh | bash
#   curl -fsSL ... | bash -s -- --version v2.0.0 --mirror https://gh-proxy.org/ --install-dir ~/.local/bin

set -euo pipefail

REPO="${MELO_REPO:-mudssky/melo}"
VERSION=""
MIRROR="${MELO_MIRROR:-}"
INSTALL_DIR="${MELO_INSTALL_DIR:-$HOME/.local/bin}"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --version)
      VERSION="${2:-}"
      shift 2
      ;;
    --mirror)
      MIRROR="${2:-}"
      shift 2
      ;;
    --install-dir)
      INSTALL_DIR="${2:-}"
      shift 2
      ;;
    -h|--help)
      echo "Usage: install.sh [--version vX.Y.Z] [--mirror <prefix>] [--install-dir <dir>]"
      exit 0
      ;;
    *)
      echo "[melo-install] Unknown argument: $1" >&2
      exit 1
      ;;
  esac
done

detect_platform() {
  local os arch
  os="$(uname -s | tr '[:upper:]' '[:lower:]')"
  arch="$(uname -m)"
  case "$os" in
    linux) os="linux" ;;
    darwin) os="darwin" ;;
    *)
      echo "[melo-install] Unsupported OS: $os" >&2
      exit 1
      ;;
  esac
  case "$arch" in
    x86_64|amd64) arch="amd64" ;;
    aarch64|arm64) arch="arm64" ;;
    *)
      echo "[melo-install] Unsupported architecture: $arch" >&2
      exit 1
      ;;
  esac
  if [[ "$os" == "darwin" && "$arch" != "arm64" ]]; then
    echo "[melo-install] macOS prebuilt binary only targets Apple Silicon (arm64)." >&2
    exit 1
  fi
  echo "${os}-${arch}"
}

with_mirror() {
  local url="$1"
  if [[ -n "$MIRROR" ]]; then
    local prefix="${MIRROR%/}"
    echo "${prefix}/${url}"
  else
    echo "$url"
  fi
}

resolve_latest_tag() {
  local api_url="https://api.github.com/repos/${REPO}/releases/latest"
  local tag
  tag="$(curl -fsSL "$api_url" | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"
  if [[ -z "$tag" ]]; then
    echo "[melo-install] Failed to resolve latest release tag from ${api_url}" >&2
    exit 1
  fi
  echo "$tag"
}

sha256_file() {
  local file="$1"
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$file" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$file" | awk '{print $1}'
  else
    echo "[melo-install] Neither sha256sum nor shasum found." >&2
    exit 1
  fi
}

PLATFORM="$(detect_platform)"
if [[ -z "$VERSION" ]]; then
  TAG="$(resolve_latest_tag)"
else
  TAG="v${VERSION#v}"
fi
CLEAN_VER="${TAG#v}"

# 幂等检查：若目标目录已安装相同版本且 melo-mcp 同在，则直接跳过下载
if [[ -x "${INSTALL_DIR}/melo" ]]; then
  INSTALLED_VER="$("${INSTALL_DIR}/melo" --version 2>/dev/null | awk '{print $2}' || true)"
  if [[ "$INSTALLED_VER" == "$CLEAN_VER" ]]; then
    echo "[melo-install] melo ${CLEAN_VER} is already installed at ${INSTALL_DIR}/melo (skipped)."
    exit 0
  fi
fi

ARCHIVE="melo-${TAG}-${PLATFORM}.tar.gz"
BASE_URL="https://github.com/${REPO}/releases/download/${TAG}"
ARCHIVE_URL="$(with_mirror "${BASE_URL}/${ARCHIVE}")"
SUMS_URL="$(with_mirror "${BASE_URL}/SHA256SUMS.txt")"

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

echo "[melo-install] Downloading ${ARCHIVE} (${TAG})..."
curl -fsSL "$ARCHIVE_URL" -o "${TMP_DIR}/${ARCHIVE}"
curl -fsSL "$SUMS_URL" -o "${TMP_DIR}/SHA256SUMS.txt"

EXPECTED_SHA="$(awk -v f="$ARCHIVE" '$2==f || $2=="*"f {print $1; exit}' "${TMP_DIR}/SHA256SUMS.txt")"
if [[ -z "$EXPECTED_SHA" ]]; then
  echo "[melo-install] Missing checksum for ${ARCHIVE} in SHA256SUMS.txt" >&2
  exit 1
fi
ACTUAL_SHA="$(sha256_file "${TMP_DIR}/${ARCHIVE}")"
if [[ "${ACTUAL_SHA,,}" != "${EXPECTED_SHA,,}" ]]; then
  echo "[melo-install] SHA-256 mismatch! expected=${EXPECTED_SHA} actual=${ACTUAL_SHA}" >&2
  exit 1
fi

tar -xzf "${TMP_DIR}/${ARCHIVE}" -C "$TMP_DIR"
mkdir -p "$INSTALL_DIR"

for bin_name in melo melo-mcp; do
  if [[ -f "${TMP_DIR}/${bin_name}" ]]; then
    install -m 0755 "${TMP_DIR}/${bin_name}" "${INSTALL_DIR}/${bin_name}.new"
    mv -f "${INSTALL_DIR}/${bin_name}.new" "${INSTALL_DIR}/${bin_name}"
  fi
done

echo "[melo-install] Installed melo ${CLEAN_VER} to ${INSTALL_DIR}"
echo "[melo-install] If running as a systemd user service, restart with: systemctl --user restart melo"
