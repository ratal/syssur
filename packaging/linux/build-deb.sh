#!/usr/bin/env bash
set -euo pipefail

if [[ $# -lt 3 ]]; then
  echo "Usage: $0 <bin-dir> <out-deb> <deb-version>" >&2
  exit 1
fi

BIN_DIR="$1"
OUT_DEB="$2"
DEB_VERSION="$3"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"

if ! command -v dpkg-deb >/dev/null 2>&1; then
  echo "Error: dpkg-deb not found in PATH" >&2
  exit 1
fi

BINARIES=(syssur-app syssur syssur-mcp syssur-server)
for bin in "${BINARIES[@]}"; do
  if [[ ! -f "$BIN_DIR/$bin" ]]; then
    echo "Error: missing binary '$BIN_DIR/$bin'" >&2
    exit 1
  fi
done

STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT

PKG_DIR="$STAGE/pkg"
mkdir -p \
  "$PKG_DIR/DEBIAN" \
  "$PKG_DIR/usr/bin" \
  "$PKG_DIR/usr/share/applications" \
  "$PKG_DIR/usr/share/mime/packages" \
  "$PKG_DIR/usr/share/icons/hicolor/scalable/apps" \
  "$PKG_DIR/usr/share/icons/hicolor/256x256/apps" \
  "$PKG_DIR/usr/share/icons/hicolor/128x128/apps" \
  "$PKG_DIR/usr/share/icons/hicolor/48x48/apps" \
  "$PKG_DIR/usr/share/doc/syssur"

for bin in "${BINARIES[@]}"; do
  install -m 0755 "$BIN_DIR/$bin" "$PKG_DIR/usr/bin/$bin"
done

install -m 0644 "$REPO_ROOT/packaging/icons/syssur.svg" \
  "$PKG_DIR/usr/share/icons/hicolor/scalable/apps/syssur.svg"
install -m 0644 "$REPO_ROOT/packaging/icons/syssur-256.png" \
  "$PKG_DIR/usr/share/icons/hicolor/256x256/apps/syssur.png"
install -m 0644 "$REPO_ROOT/packaging/icons/syssur-128.png" \
  "$PKG_DIR/usr/share/icons/hicolor/128x128/apps/syssur.png"
install -m 0644 "$REPO_ROOT/packaging/icons/syssur-48.png" \
  "$PKG_DIR/usr/share/icons/hicolor/48x48/apps/syssur.png"

cat > "$PKG_DIR/usr/share/applications/syssur.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Syssur
GenericName=SysML v2 Modeling Workbench
Comment=Interactive SysML v2 modeling, verification, and ALM synchronization workbench
Exec=syssur-app %f
Icon=syssur
Terminal=false
Categories=Development;Engineering;IDE;
MimeType=text/x-sysml;text/x-kerml;
StartupWMClass=syssur
EOF
chmod 0644 "$PKG_DIR/usr/share/applications/syssur.desktop"

cat > "$PKG_DIR/usr/share/mime/packages/syssur.xml" <<'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info">
  <mime-type type="text/x-sysml">
    <comment>SysML v2 Model File</comment>
    <glob pattern="*.sysml"/>
  </mime-type>
  <mime-type type="text/x-kerml">
    <comment>KerML Model File</comment>
    <glob pattern="*.kerml"/>
  </mime-type>
</mime-info>
EOF
chmod 0644 "$PKG_DIR/usr/share/mime/packages/syssur.xml"

cat > "$PKG_DIR/usr/share/doc/syssur/copyright" <<'EOF'
Syssur is dual-licensed under the MIT License or the Apache License, Version 2.0.
See https://github.com/ratal/syssur for full license texts (LICENSE-MIT / LICENSE-APACHE).
EOF
chmod 0644 "$PKG_DIR/usr/share/doc/syssur/copyright"

INSTALLED_SIZE="$(du -sk "$PKG_DIR/usr" | awk '{print $1}')"

cat > "$PKG_DIR/DEBIAN/control" <<EOF
Package: syssur
Version: $DEB_VERSION
Section: devel
Priority: optional
Architecture: amd64
Maintainer: Syssur Maintainers <https://github.com/ratal/syssur/issues>
Homepage: https://github.com/ratal/syssur
Installed-Size: $INSTALLED_SIZE
Depends: libc6, libgl1, libxkbcommon0, libwayland-client0 | libx11-6
Description: SysML v2 modeling workbench, CLI/MCP toolchain, and sync server
 Syssur provides a native Rust desktop SysML v2 graphical workbench (syssur-app),
 headless CI/CD & MCP server CLI (syssur / syssur-mcp), and collaborative CRDT +
 ALM/OSLC synchronization server (syssur-server).
EOF

find "$PKG_DIR" -type d -exec chmod 0755 {} +
chmod 0644 "$PKG_DIR/DEBIAN/control"

OUT_DIR="$(dirname "$OUT_DEB")"
mkdir -p "$OUT_DIR"
dpkg-deb --build --root-owner-group "$PKG_DIR" "$OUT_DEB"
echo "Built Debian package: $OUT_DEB (version $DEB_VERSION)"
