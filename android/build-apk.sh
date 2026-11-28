#!/bin/sh
# Builds the signed Android app into dist/PenNotes.apk.
#
# The signing key and its password stay on this computer and are never published:
#   android/pen-notes.keystore   the key (keep a backup: updates must be signed with it)
#   android/local.env            KEYSTORE_PASSWORD='…' and, if needed, JAVA_HOME=…
# Without them the app is signed with a throwaway key made on the spot (fine for trying it out,
# but such a build can't update an installed copy signed with the real key).
#
# Needs: the Android SDK and NDK 27 (ANDROID_HOME, ANDROID_NDK_ROOT), Rust with the
# aarch64-linux-android target, and `cargo install cargo-apk --version 0.10.0 --locked`.
set -e
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
# The programs don't carry this computer's folder names (they would show the user name).
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=~"

if [ -f android/local.env ]; then
    . android/local.env
fi
: "${ANDROID_HOME:=$HOME/Library/Android/sdk}"
if [ -z "$ANDROID_NDK_ROOT" ]; then
    ANDROID_NDK_ROOT=$(ls -d "$ANDROID_HOME"/ndk/27.* 2>/dev/null | tail -1)
fi
if [ -z "$JAVA_HOME" ] && [ -x /usr/libexec/java_home ]; then
    JAVA_HOME=$(/usr/libexec/java_home 2>/dev/null || true)
fi
export ANDROID_HOME ANDROID_NDK_ROOT JAVA_HOME

if [ -f android/pen-notes.keystore ] && [ -n "$KEYSTORE_PASSWORD" ]; then
    export CARGO_APK_RELEASE_KEYSTORE="$PWD/android/pen-notes.keystore"
    export CARGO_APK_RELEASE_KEYSTORE_PASSWORD="$KEYSTORE_PASSWORD"
else
    echo "No signing key found: using a throwaway one (target/throwaway.keystore)."
    if [ ! -f target/throwaway.keystore ]; then
        mkdir -p target
        "${JAVA_HOME:+$JAVA_HOME/bin/}keytool" -genkeypair -keystore target/throwaway.keystore -storepass android -keypass android \
            -alias throwaway -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Pen Notes test build"
    fi
    export CARGO_APK_RELEASE_KEYSTORE="$PWD/target/throwaway.keystore"
    export CARGO_APK_RELEASE_KEYSTORE_PASSWORD=android
fi

cargo apk build --release --lib
mkdir -p dist
cp target/release/apk/PenNotes.apk dist/PenNotes.apk
echo "Built dist/PenNotes.apk"
