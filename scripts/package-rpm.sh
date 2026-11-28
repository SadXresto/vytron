#!/usr/bin/env bash
# Build a distributable RPM for VYTRON.
#
# Requires rpmbuild (Fedora/RHEL/openSUSE: `dnf install rpm-build`; Debian/Ubuntu:
# `apt install rpm`). When rpmbuild is missing the script says so and exits 2 —
# it never produces a package it could not build.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

VERSION="$(grep -m1 '^version' Cargo.toml | sed -E 's/.*"(.*)".*/\1/')"
BINARY="target/release/vytron"
DIST="$ROOT/dist"
TOPDIR="$ROOT/target/rpmbuild"

if ! command -v rpmbuild >/dev/null 2>&1; then
  echo "error: rpmbuild not found. Install rpm-build (Fedora) or rpm (Debian/Ubuntu)." >&2
  exit 2
fi

if [ "${1:-}" != "--no-build" ]; then
  echo "==> building release binary"
  cargo build --release -p vytron-desktop
fi

if [ ! -f "$BINARY" ]; then
  echo "error: $BINARY is missing; run without --no-build first." >&2
  exit 1
fi

echo "==> staging sources"
STAGE="$TOPDIR/SOURCES"
rm -rf "$TOPDIR"
mkdir -p "$STAGE" "$DIST"
cp "$BINARY" "$STAGE/vytron-binary"
cp packaging/linux/vytron.desktop "$STAGE/vytron.desktop"
cp assets/linux/vytron-256.png "$STAGE/vytron-256.png"
cp assets/linux/vytron-512.png "$STAGE/vytron-512.png"
cp LICENSE "$STAGE/LICENSE"

echo "==> rpmbuild"
rpmbuild -bb packaging/linux/vytron.spec \
  --define "_topdir $TOPDIR" \
  --define "_binary_payload w9.xzdio" \
  --define "vytron_binary $ROOT/$BINARY" \
  --define "debug_package %{nil}"

RPM_PATH="$(find "$TOPDIR/RPMS" -name "vytron-${VERSION}-*.rpm" -print -quit)"
if [ -z "$RPM_PATH" ]; then
  echo "error: rpmbuild produced no package" >&2
  exit 1
fi
cp "$RPM_PATH" "$DIST/"
echo "==> RPM:      dist/$(basename "$RPM_PATH")"
