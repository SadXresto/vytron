#!/usr/bin/env bash
# Cross-build VYTRON for 64-bit Windows and wrap it in an NSIS installer.
#
# Requirements (Debian/Ubuntu package names):
#   gcc-mingw-w64-x86-64, binutils-mingw-w64-x86-64, mingw-w64-x86-64-dev,
#   nsis, nsis-common
#
#   rustup target add x86_64-pc-windows-gnu
#
# Usage: scripts/build-windows-installer.sh [--no-build]

set -euo pipefail

cd "$(dirname "$0")/.."
TARGET=x86_64-pc-windows-gnu
DIST=dist
VERSION="$(awk -F'"' '/^version/ {print $2; exit}' Cargo.toml)"

NO_BUILD=0
[[ "${1:-}" == "--no-build" ]] && NO_BUILD=1

export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER="${CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER:-x86_64-w64-mingw32-gcc}"

if [[ $NO_BUILD -eq 0 ]]; then
    echo "==> building $TARGET release"
    cargo build --release --target "$TARGET" -p vytron-desktop
fi

EXE="target/$TARGET/release/vytron.exe"
[[ -f "$EXE" ]] || { echo "error: $EXE missing; run without --no-build" >&2; exit 1; }
mkdir -p "$DIST"
cp "$EXE" "$DIST/VYTRON-$VERSION-x64.exe"
echo "==> executable: $DIST/VYTRON-$VERSION-x64.exe ($(du -h "$EXE" | cut -f1))"

command -v makensis >/dev/null 2>&1 || {
    echo "error: makensis not found (install the 'nsis' and 'nsis-common' packages)" >&2
    exit 1
}

echo "==> building installer"
# NSISDIR is required when NSIS is not installed system-wide (portable setup).
ROOT="$(pwd)"
makensis -V2 \
    -DEXE_PATH="$ROOT/$EXE" \
    -DLICENSE_PATH="$ROOT/LICENSE" \
    -DOUT_FILE="$ROOT/$DIST/Vytron-Setup-x64.exe" \
    packaging/windows/vytron.nsi

echo "==> installer: $DIST/Vytron-Setup-x64.exe ($(du -h "$DIST/Vytron-Setup-x64.exe" | cut -f1))"
