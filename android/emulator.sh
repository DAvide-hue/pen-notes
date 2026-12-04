#!/bin/sh
# Opens Pen Notes in the Android emulator: starts the "PenNotes_Tablet" virtual tablet if it isn't
# running, installs dist/PenNotes.apk (build it first with android/build-apk.sh) and opens the app.
# The tablet is made once with Android's own tools (Android 14 image, Pixel Tablet):
#   sdkmanager "emulator" "system-images;android-34;google_apis;arm64-v8a"
#   avdmanager create avd -n PenNotes_Tablet -k "system-images;android-34;google_apis;arm64-v8a" -d pixel_tablet
# Its window has buttons to turn the screen and a "…" panel for more (keyboard, location, files).
# Usage: sh android/emulator.sh
set -e
cd "$(dirname "$0")/.."
SDK="${ANDROID_HOME:-$HOME/Library/Android/sdk}"
ADB="$SDK/platform-tools/adb"
AVD="${PEN_NOTES_AVD:-PenNotes_Tablet}"

if ! "$ADB" devices | grep -q '^emulator-'; then
    nohup "$SDK/emulator/emulator" -avd "$AVD" -no-boot-anim -no-snapshot-save > /dev/null 2>&1 &
    echo "Starting $AVD…"
    "$ADB" wait-for-device
    until [ "$("$ADB" shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" = 1 ]; do sleep 2; done
fi
"$ADB" install -r dist/PenNotes.apk
"$ADB" shell am start -n com.craftanything.pennotes/android.app.NativeActivity > /dev/null
echo "Pen Notes is open in the emulator. Its messages: $ADB logcat -s PenNotes RustStdoutStderr"
