# Android version

Android 8.0 or newer. Install it from F-Droid (once it's there) or with the APK from the Releases
page: copy it to the phone or tablet and open it (allow "install unknown apps" when asked).

One finger writes with the current tool, two fingers scroll between pages and pinch to zoom. With
an active pen, "Pen only" (Settings) lets only the pen write: fingers scroll and zoom, and a
hand resting on the screen does nothing. In that mode a finger tap on a line, a shape or a picture
selects it (pull its handles to change it, drag it to move it, tap again to pick what's under it),
and touching and holding an empty spot gives Paste and Select all. A hardware keyboard works as on
a computer: Ctrl+C, X, V, Z, Y, A, D, Delete, and keys held down repeat.

Tap the page with two fingers to undo, with three to redo. Hold the pen's side button while you
write (or turn the pen round, if it has an eraser end) to erase; the tool comes back when the pen
lifts. A tap with the side button held brings the pens, Undo and Paste to where the pen is. A pen
held just above the screen shows a dot where its ink will land, and hovering over
a button shows what it does (not on e-ink, where every move would redraw the screen).

Buttons take one tap even with a hand on the screen, and a tap may slide a little (16 points,
about 2.5 mm) and still count: some pens, TCL's T-Pen for one, touch the screen a moment before
the tip lands. A touch Android cancels as a palm leaves no ink.

On an e-ink tablet the app turns on "E-ink screen" (Settings) by itself: no animations or
shadows, crisp ink, and the screen is drawn again only when something changes, with one clean
refresh when you turn the page or change screen ("Refresh the screen" in the same menu does it by
hand). The pen keeps up best with the tablet's own fast mode: on a Boox, choose Fast or Ultrafast
for Pen Notes in the E-Ink Center. To see what the app found, run
`adb logcat -s PenNotes`.

## Building

    sh android/build-apk.sh        # makes dist/PenNotes.apk
    sh android/emulator.sh         # opens it in the Android emulator (see the script for setup)
    python3 android/ui-test.py     # taps, strokes and keys on the emulator, checked on screenshots

`ui-test.py` wipes the app's data on the emulator (never on a real device), then checks that a
single pen tap picks a tool (also one that slides a little), shapes and lines snap clean, a finger
tap selects a shape and its handles reshape it, the lasso takes a whole stroke, copy and paste work
by touch and by keyboard, typing works and a held Delete key keeps deleting, and that the app sits
idle without using the processor. It also checks what is around the page (the pen case, the page
numbers, the tabs, the shelf) and counts the taps the everyday things take. `--only first`,
`writing`, `layout` or `shelf` runs one part. Screenshots of each step go to `dist/ui-test/`. It
makes adb run as root on the emulator, for the touches that `adb shell input` can't make.

Needs the Android SDK (`ANDROID_HOME`) with a platform and build-tools, NDK 27 (`ANDROID_NDK_ROOT`,
found by itself under `$ANDROID_HOME/ndk`), a Java JDK (`JAVA_HOME`), Rust with
`rustup target add aarch64-linux-android`, and `cargo install cargo-apk --version 0.10.0 --locked`.

The app is Rust, plus two small Java files: `android/java/…/TextInput.java` lets Android's
on-screen keyboard type into text boxes (accented letters, suggestions, swipe typing, dictation),
and `Eink.java` tells whether the screen is e-ink and asks it for a clean refresh, with the same
calls open-source readers such as KOReader make, looked up by name (a tablet without them just
skips the refresh; no closed SDK is used). `build.rs` compiles them with `javac` and the SDK's
`d8` into the app's library. If they're missing the app still builds, with a warning: the
on-screen keyboard only types plain letters and e-ink screens aren't recognised by themselves (the
option in Settings still works).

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
