# Android version

Android 8.0 or newer. Install it from F-Droid (once it's there) or with the APK from the Releases
page: copy it to the phone or tablet and open it (allow "install unknown apps" when asked).

One finger writes with the current tool, two fingers scroll between pages and pinch to zoom. With
an active pen, "Pen only" (••• menu) lets only the pen write: fingers scroll and zoom, and a
hand resting on the screen does nothing.

## Building

    sh android/build-apk.sh        # makes dist/PenNotes.apk

Needs the Android SDK (`ANDROID_HOME`) with a platform and build-tools, NDK 27 (`ANDROID_NDK_ROOT`,
found by itself under `$ANDROID_HOME/ndk`), a Java JDK (`JAVA_HOME`), Rust with
`rustup target add aarch64-linux-android`, and `cargo install cargo-apk --version 0.10.0 --locked`.

The app is Rust, plus one small Java file: `android/java/…/TextInput.java` lets Android's on-screen
keyboard type into text boxes (accented letters, suggestions, swipe typing, dictation). `build.rs`
compiles it with `javac` and the SDK's `d8` into the app's library. If they're missing the app
still builds, with a warning, and the on-screen keyboard only types plain letters.

## The signing key

Android only installs an update over an app signed with the same key, so the release key is kept
outside the repository, on the computer that builds:

- `android/pen-notes.keystore`: the key. Keep a backup somewhere safe: if it's lost, copies
  installed with it can only be replaced by uninstalling them first.
- `android/local.env`: `KEYSTORE_PASSWORD='…'` (and `JAVA_HOME=…` if Java isn't found by itself).

Both are listed in `.gitignore`. Without them, `build-apk.sh` signs with a throwaway key made on
the spot, which is fine for trying the app out.

## Releases

The version in `Cargo.toml` becomes the app's version. Its version code (what Android compares to
know which build is newer) is 16777216 + major × 65536 + minor × 256 + patch: 1.0.0 is 16842752.
For each release raise the version, add `fastlane/metadata/android/*/changelogs/<version code>.txt`
and tag the commit `v<version>`: F-Droid builds the tags.

## F-Droid

`fdroid/com.craftanything.pennotes.yml` is the build recipe for F-Droid, with the steps to send it.
F-Droid builds the app from the source and signs it with its own key, so the F-Droid version can't
update a copy installed from an APK signed with yours (and the other way round): move from one to
the other by syncing or exporting your notebooks first, then uninstalling.

The store texts, icon and screenshots are in `fastlane/metadata/android` (English and Italian).
