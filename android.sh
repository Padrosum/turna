#!/bin/bash
set -eu
export ANDROID_HOME="${ANDROID_HOME:-$PWD/sdk}"
export ANDROID_NDK_ROOT="${ANDROID_NDK_ROOT:-$ANDROID_HOME/ndk/android-ndk-r27d}"
export ANDROID_NDK_HOME="$ANDROID_NDK_ROOT"
export JAVA_HOME="${JAVA_HOME:-$HOME/.local/share/PrismLauncher/java/java-runtime-epsilon}"
export PATH="$JAVA_HOME/bin:$ANDROID_HOME/build-tools/35.0.0:$PATH"
export CARGO_BUILD_JOBS=8
if [[ -z "${CARGO_APK_RELEASE_KEYSTORE:-}" ]]; then
  export CARGO_APK_RELEASE_KEYSTORE="$PWD/target/turna-test.keystore"
  export CARGO_APK_RELEASE_KEYSTORE_PASSWORD=android
  mkdir -p target
  if [[ ! -f "$CARGO_APK_RELEASE_KEYSTORE" ]]; then
    keytool -genkeypair -keystore "$CARGO_APK_RELEASE_KEYSTORE" -storepass android -keypass android -alias turna -keyalg RSA -keysize 3072 -validity 3650 -dname "CN=Turna Local Test"
  fi
fi
cargo apk build --lib "$@"
