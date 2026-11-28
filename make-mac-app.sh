#!/bin/sh
# Builds "Pen Notes.app" into dist/ (a normal Mac app you can put in Applications).
# Usage: sh make-mac-app.sh
set -e
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"
# The programs don't carry this computer's folder names (they would show the user name).
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=~"

cargo build --release
cargo run --release --example make_icon -- target/AppIcon.iconset
iconutil -c icns target/AppIcon.iconset -o target/AppIcon.icns

APP="dist/Pen Notes.app"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/pen_notes "$APP/Contents/MacOS/Pen Notes"
cp target/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"
VERSION=$(grep -m1 '^version' Cargo.toml | sed 's/.*"\(.*\)".*/\1/')
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Pen Notes</string>
  <key>CFBundleDisplayName</key><string>Pen Notes</string>
  <key>CFBundleIdentifier</key><string>com.craftanything.pennotes</string>
  <key>CFBundleExecutable</key><string>Pen Notes</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
</dict>
</plist>
PLIST
codesign --force --deep --sign - "$APP"
echo "Built $APP"
