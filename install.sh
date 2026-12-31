#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
[[ "$(uname -sm)" == "Linux x86_64" ]]
binary=./turna
if [[ ! -x "$binary" ]]; then
    cargo build --release --locked
    binary=target/release/turna
fi
bin="$HOME/.local/bin"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
mkdir -p "$bin" "$data/applications" "$data/icons/hicolor/scalable/apps"
tmp=$(mktemp "$bin/.turna-XXXXXX")
trap 'rm -f "$tmp"' EXIT
install -m755 "$binary" "$tmp"
mv -fT "$tmp" "$bin/turna"
install -m644 bird.svg "$data/icons/hicolor/scalable/apps/turna.svg" 2>/dev/null || install -m644 src/bird.svg "$data/icons/hicolor/scalable/apps/turna.svg"
cat >"$data/applications/dev.padros.turna.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Turna
Comment=XMPP ile mesajlaş
Exec="$bin/turna"
Icon=turna
Terminal=false
Categories=Network;InstantMessaging;
Keywords=Chat;XMPP;Jabber;
DESKTOP
if command -v update-desktop-database >/dev/null; then update-desktop-database "$data/applications"; fi
