#!/usr/bin/env bash
# Build VYTRON's Linux release artefacts.
#
#   scripts/package-linux.sh [--no-build]
#
# Produces, in dist/:
#   * vytron-<version>-x86_64.deb        (always, via dpkg-deb)
#   * VYTRON-<version>-x86_64.AppImage   (when appimagetool is available)
#
# AppImages are optional because appimagetool is a separate download; the script
# says so instead of silently skipping the step.

set -euo pipefail

cd "$(dirname "$0")/.."
VERSION="$(awk -F'"' '/^version/ {print $2; exit}' Cargo.toml)"
ARCH=x86_64
DIST=dist
APPDIR="$DIST/VYTRON.AppDir"

NO_BUILD=0
[[ "${1:-}" == "--no-build" ]] && NO_BUILD=1

if [[ $NO_BUILD -eq 0 ]]; then
    echo "==> building release binary"
    cargo build --release -p vytron-desktop
fi

BIN_SRC="target/release/vytron"
[[ -x "$BIN_SRC" ]] || { echo "error: $BIN_SRC missing; run without --no-build" >&2; exit 1; }
BIN_SIZE=$(stat -c%s "$BIN_SRC")
echo "==> release binary: $BIN_SRC ($((BIN_SIZE / 1024 / 1024)) MiB)"

mkdir -p "$DIST"

# ---------------------------------------------------------------- app files ---
install_tree() {
    local root="$1"
    install -Dm755 "$BIN_SRC"                  "$root/usr/bin/vytron"
    install -Dm644 assets/linux/vytron-256.png "$root/usr/share/icons/hicolor/256x256/apps/vytron.png"
    install -Dm644 assets/linux/vytron-512.png "$root/usr/share/icons/hicolor/512x512/apps/vytron.png"
    install -Dm644 packaging/linux/vytron.desktop "$root/usr/share/applications/vytron.desktop"
    install -Dm644 LICENSE                     "$root/usr/share/doc/vytron/copyright"
}

# -------------------------------------------------------------------- DEB ----
DEB_ROOT="$DIST/deb-root"
rm -rf "$DEB_ROOT"
install_tree "$DEB_ROOT"

mkdir -p "$DEB_ROOT/DEBIAN"
cat > "$DEB_ROOT/DEBIAN/control" <<CONTROL
Package: vytron
Version: $VERSION
Section: utils
Priority: optional
Architecture: amd64
Maintainer: VYTRON LABS <maintainers@vytron.invalid>
Installed-Size: $((BIN_SIZE / 1024))
Depends: libc6 (>= 2.31), libx11-6, libxkbcommon0, libgl1
Recommends: libwayland-client0
Description: System intelligence and optimization for older computers
 VYTRON detects real hardware, monitors CPU and memory, analyses startup
 applications, checks gaming compatibility, benchmarks local workloads and
 generates diagnostic reports. It works fully offline with no telemetry and
 no account.
CONTROL

mkdir -p "$DEB_ROOT/usr/share/doc/vytron"
(cd "$DEB_ROOT" && find usr -type f | sort | while read -r f; do
    echo "$(md5sum "$f" | cut -d' ' -f1)  $f"
done) > "$DEB_ROOT/DEBIAN/md5sums"

DEB="$DIST/vytron-${VERSION}-amd64.deb"
dpkg-deb --root-owner-group --build "$DEB_ROOT" "$DEB" >/dev/null
echo "==> DEB:      $DEB ($(du -h "$DEB" | cut -f1))"

# ---------------------------------------------------------------- AppImage ----
if command -v appimagetool >/dev/null 2>&1; then
    rm -rf "$APPDIR"
    install_tree "$APPDIR"
    cp assets/linux/vytron-256.png "$APPDIR/vytron.png"
    cp assets/linux/vytron-256.png "$APPDIR/.DirIcon"
    cat > "$APPDIR/vytron.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=VYTRON
Comment=Hardware analysis, monitoring and safe optimization
Exec=vytron
Icon=vytron
Categories=System;Monitor;Utility;
Terminal=false
DESKTOP
    cat > "$APPDIR/AppRun" <<'APPRUN'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
exec "$HERE/usr/bin/vytron" "$@"
APPRUN
    chmod +x "$APPDIR/AppRun"
    ARCH=x86_64 appimagetool --no-appstream "$APPDIR" "$DIST/VYTRON-${VERSION}-x86_64.AppImage"
    echo "==> AppImage: $DIST/VYTRON-${VERSION}-x86_64.AppImage"
else
    echo "==> AppImage skipped: appimagetool is not installed."
    echo "    Download it from https://github.com/AppImage/appimagetool/releases and re-run."
fi

echo
echo "Artefacts in $DIST:"
ls -1 "$DIST" | grep -E '\.(deb|AppImage)$' || true
