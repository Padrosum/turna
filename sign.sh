#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
key="${TURNA_SIGNING_KEY:-$HOME/.config/turna/update.pem}"
cmp src/update.pub <(openssl pkey -in "$key" -pubout -outform DER | tail -c32)
version=$(sed -n 's/^version="\([^"]*\)"/\1/p' Cargo.toml)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
cd dist
sha256sum -c SHA256SUMS
tmp=$(mktemp -d)
trap 'rm -f "$tmp/body" "$tmp/sig"; rmdir "$tmp"' EXIT
printf 'turna-v1 %s %s %s\n' "$version" "$(sha256sum turna |cut -d' ' -f1)" "$(sha256sum Turna-arm64.apk |cut -d' ' -f1)" >"$tmp/body"
openssl pkeyutl -sign -inkey "$key" -rawin -in "$tmp/body" -out "$tmp/sig"
cat "$tmp/sig" "$tmp/body" > turna.update
# AppImage ve Windows ayrı imzalanır, 0.8 ve öncesi turna.update içinde yeni alan kabul etmez.
for pair in appimage:Turna-x86_64.AppImage windows:turna.exe; do
    printf 'turna-%s-v1 %s %s\n' "${pair%%:*}" "$version" "$(sha256sum "${pair#*:}" |cut -d' ' -f1)" >"$tmp/body"
    openssl pkeyutl -sign -inkey "$key" -rawin -in "$tmp/body" -out "$tmp/sig"
    cat "$tmp/sig" "$tmp/body" > "turna-${pair%%:*}.update"
done
sha256sum turna turna.exe Turna-* turna*.update > SHA256SUMS
