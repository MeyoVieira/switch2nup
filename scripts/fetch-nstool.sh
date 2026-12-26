#!/usr/bin/env bash
set -euo pipefail

# Downloads the official jakcron/nstool release binary and places it where
# Tauri's externalBin expects it: src-tauri/binaries/nstool-<target-triple>[.exe]
#
# Usage:
#   ./scripts/fetch-nstool.sh                            # auto-detect host target
#   ./scripts/fetch-nstool.sh x86_64-unknown-linux-gnu
#   ./scripts/fetch-nstool.sh x86_64-pc-windows-msvc
#   ./scripts/fetch-nstool.sh aarch64-apple-darwin
#   ./scripts/fetch-nstool.sh x86_64-apple-darwin

NSTOOL_VERSION="${NSTOOL_VERSION:-v1.9.2}"
ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
BIN_DIR="$ROOT_DIR/src-tauri/binaries"
mkdir -p "$BIN_DIR"

TARGET="${1:-}"
if [ -z "$TARGET" ]; then
  OS="$(uname -s)"
  ARCH="$(uname -m)"
  case "${OS}-${ARCH}" in
    Linux-x86_64)               TARGET="x86_64-unknown-linux-gnu" ;;
    Darwin-arm64)               TARGET="aarch64-apple-darwin" ;;
    Darwin-x86_64)              TARGET="x86_64-apple-darwin" ;;
    MINGW*-x86_64|MSYS*-x86_64) TARGET="x86_64-pc-windows-msvc" ;;
    *)
      echo "Unsupported host platform: ${OS}-${ARCH}" >&2
      exit 1
      ;;
  esac
fi

case "$TARGET" in
  x86_64-unknown-linux-gnu)
    ASSET="nstool-${NSTOOL_VERSION}-ubuntu_x86_64.zip"
    BIN_NAME="nstool"
    OUT_NAME="nstool-x86_64-unknown-linux-gnu"
    ;;
  x86_64-pc-windows-msvc)
    ASSET="nstool-${NSTOOL_VERSION}-win_x64.zip"
    BIN_NAME="nstool.exe"
    OUT_NAME="nstool-x86_64-pc-windows-msvc.exe"
    ;;
  aarch64-apple-darwin)
    ASSET="nstool-${NSTOOL_VERSION}-macos_arm64.zip"
    BIN_NAME="nstool"
    OUT_NAME="nstool-aarch64-apple-darwin"
    ;;
  x86_64-apple-darwin)
    ASSET="nstool-${NSTOOL_VERSION}-macos_x86_64.zip"
    BIN_NAME="nstool"
    OUT_NAME="nstool-x86_64-apple-darwin"
    ;;
  *)
    echo "Unsupported target triple: $TARGET" >&2
    exit 1
    ;;
esac

OUT_PATH="$BIN_DIR/$OUT_NAME"
if [ -f "$OUT_PATH" ] && [ "${FORCE_DOWNLOAD:-0}" != "1" ]; then
  echo "nstool already present at $OUT_PATH"
  exit 0
fi

URL="https://github.com/jakcron/nstool/releases/download/${NSTOOL_VERSION}/${ASSET}"
TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

echo "Downloading $URL ..."
curl -fsSL "$URL" -o "$TMP_DIR/nstool.zip"
if command -v unzip >/dev/null 2>&1; then
  unzip -q "$TMP_DIR/nstool.zip" -d "$TMP_DIR/extracted"
else
  WIN_ZIP="$(cygpath -w "$TMP_DIR/nstool.zip")"
  WIN_DEST="$(cygpath -w "$TMP_DIR/extracted")"
  powershell.exe -NoProfile -Command "Expand-Archive -Path '$WIN_ZIP' -DestinationPath '$WIN_DEST' -Force"
fi

FOUND="$(find "$TMP_DIR/extracted" -type f -name "$BIN_NAME" | head -n 1)"
if [ -z "$FOUND" ]; then
  echo "Could not find $BIN_NAME inside $ASSET" >&2
  exit 1
fi

cp "$FOUND" "$OUT_PATH"
chmod +x "$OUT_PATH" 2>/dev/null || true
echo "Installed $OUT_PATH"
