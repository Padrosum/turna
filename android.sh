#!/bin/bash
# Kullanım: ./android.sh [aarch64|x86_64] [ek cargo seçenekleri]
set -euo pipefail
cd "$(dirname "$0")"
arch="${1:-aarch64}"
shift || true
case "$arch" in
  aarch64) abi=arm64-v8a ;;
  x86_64) abi=x86_64 ;;
  *) echo "Bilinmeyen mimari: $arch" >&2; exit 1 ;;
esac
target="$arch-linux-android"
export ANDROID_HOME="${ANDROID_HOME:-$PWD/sdk}"
export ANDROID_NDK_ROOT="${ANDROID_NDK_ROOT:-$ANDROID_HOME/ndk/android-ndk-r30}"
export ANDROID_NDK_HOME="$ANDROID_NDK_ROOT" ANDROID_NDK="$ANDROID_NDK_ROOT"
export JAVA_HOME="${JAVA_HOME:-$HOME/.local/share/PrismLauncher/java/java-runtime-epsilon}"
export PATH="$JAVA_HOME/bin:$ANDROID_HOME/build-tools/35.0.0:$PATH"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-8}"
llvm="$ANDROID_NDK_ROOT/toolchains/llvm/prebuilt/linux-x86_64/bin"
env="${target//-/_}"
export "CC_$env=$llvm/${target}26-clang" "CXX_$env=$llvm/${target}26-clang++" "AR_$env=$llvm/llvm-ar"
export "CARGO_TARGET_${env^^}_LINKER=$llvm/${target}26-clang"
if [[ -z "${CARGO_APK_RELEASE_KEYSTORE:-}" ]]; then
  CARGO_APK_RELEASE_KEYSTORE="$PWD/target/turna-test.keystore"
  CARGO_APK_RELEASE_KEYSTORE_PASSWORD=android
  mkdir -p target
  if [[ ! -f "$CARGO_APK_RELEASE_KEYSTORE" ]]; then
    keytool -genkeypair -keystore "$CARGO_APK_RELEASE_KEYSTORE" -storepass android -keypass android -alias turna -keyalg RSA -keysize 3072 -validity 3650 -dname "CN=Turna Local Test"
  fi
fi
export CARGO_APK_RELEASE_KEYSTORE_PASSWORD

cargo build --lib --release --locked --target "$target" "$@"

version=$(sed -n 's/^version="\([^"]*\)"/\1/p' Cargo.toml)
IFS=. read -r major minor patch <<<"$version"
code=$(((1 << 24) | (major << 16) | (minor << 8) | patch))
platform="$ANDROID_HOME/platforms/android-35/android.jar"
out="target/android/$arch"
rm -rf "$out"
mkdir -p "$out/gen" "$out/classes" "$out/apk/lib/$abi"
package=(aapt package -f -M android/AndroidManifest.xml -S android/res -I "$platform"
  --min-sdk-version 26 --target-sdk-version 35 --version-code "$code" --version-name "$version")
"${package[@]}" -J "$out/gen" -F "$out/apk/turna.apk"
javac -nowarn -encoding UTF-8 -source 11 -target 11 -Xlint:-options -classpath "$platform" -d "$out/classes" \
  $(find android/java "$out/gen" -name '*.java')
d8 --release --min-api 26 --lib "$platform" --output "$out/apk" $(find "$out/classes" -name '*.class')
"$llvm/llvm-strip" -o "$out/apk/lib/$abi/libturna.so" "target/$target/release/libturna.so"
(cd "$out/apk" && aapt add turna.apk classes.dex "lib/$abi/libturna.so" >/dev/null)
mkdir -p target/release/apk
apk="target/release/apk/turna-$arch.apk"
zipalign -f -p 4 "$out/apk/turna.apk" "$apk"
apksigner sign --ks "$CARGO_APK_RELEASE_KEYSTORE" --ks-pass env:CARGO_APK_RELEASE_KEYSTORE_PASSWORD "$apk"
echo "$apk"
