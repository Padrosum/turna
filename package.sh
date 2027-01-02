#!/bin/bash
set -eu
cd "$(dirname "$0")"
# Windows dosyaları GitHub Actions'ta üretilir, önce dist içine indirilir: docs/GELISTIRME.md
[[ -f dist/turna.exe && -f dist/Turna-windows-x86_64-kurulum.exe ]]
./linux/build.sh
./android.sh aarch64
export JAVA_HOME="${JAVA_HOME:-$HOME/.local/share/PrismLauncher/java/java-runtime-epsilon}"
export PATH="$JAVA_HOME/bin:${ANDROID_HOME:-$PWD/sdk}/build-tools/35.0.0:$PATH"
apk=target/release/apk/turna-aarch64.apk
apksigner verify --verbose "$apk"
aapt dump badging "$apk" | grep -E 'package:|Version:|permission:|native-code:|launchable-activity'
mkdir -p dist
cp "$apk" dist/Turna-arm64.apk
tar -czf dist/Turna-linux-x86_64.tar.gz README.md README.en.md LICENSE docs install.sh src/bird.svg -C dist turna
tar -czf dist/Turna-source.tar.gz README.md README.en.md LICENSE docs DESIGN.md turna.doap Cargo.toml Cargo.lock build.rs android.sh package.sh install.sh sign.sh server linux windows src android server_test.py tests .gitignore
cd dist
sha256sum turna turna.exe Turna-* >SHA256SUMS
sha256sum -c SHA256SUMS
