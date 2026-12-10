#!/usr/bin/env bash
set -euo pipefail

if [[ $# -lt 3 ]]; then
  echo "Usage: $0 <bin-dir> <out-zip> <app-version>" >&2
  exit 1
fi

BIN_DIR="$1"
OUT_ZIP="$2"
APP_VERSION="$3"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"

if [[ ! -f "$BIN_DIR/syssur-app" ]]; then
  echo "Error: missing binary '$BIN_DIR/syssur-app'" >&2
  exit 1
fi

STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT

BUNDLE_ROOT="$STAGE/Syssur-macos-arm64"
APP_DIR="$BUNDLE_ROOT/Syssur.app"
mkdir -p "$APP_DIR/Contents/MacOS" "$APP_DIR/Contents/Resources" "$BUNDLE_ROOT/bin"

install -m 0755 "$BIN_DIR/syssur-app" "$APP_DIR/Contents/MacOS/syssur-app"
install -m 0644 "$REPO_ROOT/packaging/icons/Syssur.icns" "$APP_DIR/Contents/Resources/Syssur.icns"
install -m 0644 "$REPO_ROOT/packaging/icons/syssur.svg" "$APP_DIR/Contents/Resources/syssur.svg"

for cli in syssur syssur-mcp syssur-server; do
  if [[ ! -f "$BIN_DIR/$cli" ]]; then
    echo "Error: missing binary '$BIN_DIR/$cli'" >&2
    exit 1
  fi
  install -m 0755 "$BIN_DIR/$cli" "$BUNDLE_ROOT/bin/$cli"
done

for doc in README.md LICENSE-MIT LICENSE-APACHE; do
  if [[ -f "$REPO_ROOT/$doc" ]]; then
    install -m 0644 "$REPO_ROOT/$doc" "$BUNDLE_ROOT/$doc"
  fi
done

cat > "$APP_DIR/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>en</string>
  <key>CFBundleDisplayName</key>
  <string>Syssur</string>
  <key>CFBundleExecutable</key>
  <string>syssur-app</string>
  <key>CFBundleIconFile</key>
  <string>Syssur</string>
  <key>CFBundleIdentifier</key>
  <string>io.github.ratal.syssur</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>Syssur</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>$APP_VERSION</string>
  <key>CFBundleVersion</key>
  <string>$APP_VERSION</string>
  <key>LSMinimumSystemVersion</key>
  <string>12.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeExtensions</key>
      <array>
        <string>sysml</string>
        <string>kerml</string>
      </array>
      <key>CFBundleTypeName</key>
      <string>SysML v2 Model</string>
      <key>CFBundleTypeRole</key>
      <string>Editor</string>
    </dict>
  </array>
</dict>
</plist>
EOF

OUT_ABS="$(cd "$(dirname "$OUT_ZIP")" 2>/dev/null || (mkdir -p "$(dirname "$OUT_ZIP")" && cd "$(dirname "$OUT_ZIP")"); pwd)/$(basename "$OUT_ZIP")"
rm -f "$OUT_ABS"

if command -v zip >/dev/null 2>&1; then
  (cd "$BUNDLE_ROOT" && zip -r -y "$OUT_ABS" .)
elif command -v python3 >/dev/null 2>&1; then
  python3 - "$BUNDLE_ROOT" "$OUT_ABS" <<'PY'
import os, sys, zipfile
root, out_zip = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(out_zip, "w", compression=zipfile.ZIP_DEFLATED) as zf:
    for base, _, files in os.walk(root):
        for f in sorted(files):
            full = os.path.join(base, f)
            rel = os.path.relpath(full, root)
            zi = zipfile.ZipInfo.from_file(full, rel)
            zi.external_attr = (os.stat(full).st_mode & 0xFFFF) << 16
            with open(full, "rb") as fh:
                zf.writestr(zi, fh.read())
PY
else
  echo "Error: neither zip nor python3 found" >&2
  exit 1
fi

echo "Built macOS package: $OUT_ABS (version $APP_VERSION)"
