#!/usr/bin/env bash
set -euo pipefail

# Installs the user-local Syssur desktop entry and hicolor icons into ~/.local/share
# so GNOME (Wayland & X11) displays the Syssur icon in the dock and Alt+Tab even when
# launching `syssur-app` directly from the command line or `cargo run -p syssur-app`.

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}"

mkdir -p \
  "$DATA_HOME/applications" \
  "$DATA_HOME/icons/hicolor/scalable/apps" \
  "$DATA_HOME/icons/hicolor/256x256/apps" \
  "$DATA_HOME/icons/hicolor/128x128/apps" \
  "$DATA_HOME/icons/hicolor/48x48/apps"

install -m 0644 "$REPO_ROOT/packaging/icons/syssur.svg" \
  "$DATA_HOME/icons/hicolor/scalable/apps/syssur.svg"
install -m 0644 "$REPO_ROOT/packaging/icons/syssur-256.png" \
  "$DATA_HOME/icons/hicolor/256x256/apps/syssur.png"
install -m 0644 "$REPO_ROOT/packaging/icons/syssur-128.png" \
  "$DATA_HOME/icons/hicolor/128x128/apps/syssur.png"
install -m 0644 "$REPO_ROOT/packaging/icons/syssur-48.png" \
  "$DATA_HOME/icons/hicolor/48x48/apps/syssur.png"

EXEC_BIN="${1:-syssur-app}"
cat > "$DATA_HOME/applications/syssur.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Syssur
GenericName=SysML v2 Modeling Workbench
Comment=Interactive SysML v2 modeling, verification, and ALM synchronization workbench
Exec=$EXEC_BIN %f
Icon=syssur
Terminal=false
Categories=Development;Engineering;IDE;
MimeType=text/x-sysml;text/x-kerml;
StartupWMClass=syssur
EOF
chmod 0644 "$DATA_HOME/applications/syssur.desktop"

if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -f -t "$DATA_HOME/icons/hicolor" >/dev/null 2>&1 || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "$DATA_HOME/applications" >/dev/null 2>&1 || true
fi

echo "Installed Syssur desktop entry and icons into $DATA_HOME (StartupWMClass=syssur)."
