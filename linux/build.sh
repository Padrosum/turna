#!/bin/bash
# Taşınabilir Linux dosyasını ve AppImage'ı üretir: dist/turna, dist/Turna-x86_64.AppImage
set -euo pipefail
cd "$(dirname "$0")/.."
tools=target/araclar
mkdir -p "$tools" target/docker/cargo target/docker/linux dist
get() {
    [[ -f "$tools/$2" ]] || curl -fsSL "https://github.com/AppImage/$1/$2" -o "$tools/$2"
    echo "$3  $tools/$2" | sha256sum -c --quiet
}
get appimagetool/releases/download/1.9.1 appimagetool-x86_64.AppImage ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
get type2-runtime/releases/download/20251108 runtime-x86_64 2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
docker build -q -t turna-linux linux
docker run --rm -u "$(id -u):$(id -g)" -e HOME=/tmp -e CARGO_HOME=/c -e CARGO_TARGET_DIR=/w/target/docker/linux \
    -v "$PWD/target/docker/cargo:/c" -v "$PWD:/w" -w /w turna-linux cargo build --release --locked
cp target/docker/linux/release/turna dist/turna
need=$(objdump -T dist/turna | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -1)
echo "En az $need"
[[ "$(printf '%s\n' GLIBC_2.35 "$need" | sort -V | tail -1)" == GLIBC_2.35 ]]
app=target/appdir
rm -rf "$app"
mkdir -p "$app/usr/bin" "$app/usr/share/icons/hicolor/scalable/apps"
cp dist/turna "$app/usr/bin/turna"
# X11 klavye kitaplığı her sistemde kurulu değil, yoksa Turna açılmaz. AppImage kendi kopyasını taşır.
docker run --rm -u "$(id -u):$(id -g)" -v "$PWD/$app:/a" turna-linux bash -euc '
    mkdir -p /a/usr/lib /a/usr/share/doc
    cp -L /usr/lib/x86_64-linux-gnu/{libxkbcommon.so.0,libxkbcommon-x11.so.0,libxcb-xkb.so.1} /a/usr/lib/
    for p in libxkbcommon0 libxkbcommon-x11-0 libxcb-xkb1; do cp -L "/usr/share/doc/$p/copyright" "/a/usr/share/doc/$p"; done
    patchelf --force-rpath --set-rpath "\$ORIGIN/../lib" /a/usr/bin/turna'
cp src/bird.svg "$app/turna.svg"
cp src/bird.svg "$app/usr/share/icons/hicolor/scalable/apps/turna.svg"
ln -s turna.svg "$app/.DirIcon"
ln -s usr/bin/turna "$app/AppRun"
cat >"$app/dev.padros.turna.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Turna
Comment=XMPP ile mesajlaş
Exec=turna
Icon=turna
Terminal=false
Categories=Network;InstantMessaging;
Keywords=Chat;XMPP;Jabber;
DESKTOP
chmod +x "$tools/appimagetool-x86_64.AppImage"
ARCH=x86_64 "$tools/appimagetool-x86_64.AppImage" --appimage-extract-and-run --no-appstream \
    --runtime-file "$tools/runtime-x86_64" "$app" dist/Turna-x86_64.AppImage
