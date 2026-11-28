#!/bin/sh
# Builds Pen Notes for Linux (64-bit PC) into dist/pen-notes-linux-x86_64.tar.gz.
# On Linux it uses the normal Rust compiler. On a Mac it cross-compiles with zig:
#   rustup target add x86_64-unknown-linux-gnu
#   brew install zig && cargo install cargo-zigbuild --locked
# Usage: sh make-linux.sh
set -e
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"
# The programs don't carry this computer's folder names (they would show the user name).
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=~"

T=x86_64-unknown-linux-gnu
if [ "$(uname -s)" = Linux ] && [ "$(uname -m)" = x86_64 ]; then
    cargo build --release
    BIN=target/release/pen_notes
else
    # glibc 2.28 or newer: Debian 10, Ubuntu 18.10, Fedora 29 and later.
    cargo zigbuild --release --target "$T.2.28"
    BIN="target/$T/release/pen_notes"
fi

OUT=dist/pen-notes-linux-x86_64
rm -rf "$OUT"
mkdir -p "$OUT"
cp "$BIN" "$OUT/pen-notes"
cp assets/icon-256.png "$OUT/pen-notes.png"
cat > "$OUT/pen-notes.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=Pen Notes
Comment=Handwritten notebooks
Exec=pen-notes
Icon=pen-notes
Terminal=false
Categories=Office;Education;
StartupWMClass=pen-notes
DESKTOP
cat > "$OUT/install.sh" <<'INSTALL'
#!/bin/sh
# Installs Pen Notes for this user only (no password needed): the program in ~/.local/bin and an
# entry in the applications menu. Run it again to update; remove those three files to uninstall.
set -e
cd "$(dirname "$0")"
mkdir -p "$HOME/.local/bin" "$HOME/.local/share/applications" "$HOME/.local/share/icons/hicolor/256x256/apps"
cp pen-notes "$HOME/.local/bin/pen-notes"
chmod +x "$HOME/.local/bin/pen-notes"
cp pen-notes.png "$HOME/.local/share/icons/hicolor/256x256/apps/pen-notes.png"
sed "s|^Exec=.*|Exec=$HOME/.local/bin/pen-notes|" pen-notes.desktop > "$HOME/.local/share/applications/pen-notes.desktop"
echo "Pen Notes is installed: find it in the applications menu, or run ~/.local/bin/pen-notes"
INSTALL
chmod +x "$OUT/pen-notes" "$OUT/install.sh"
cp README.md LICENSE "$OUT/"
tar -C dist -czf "$OUT.tar.gz" "$(basename "$OUT")"
echo "Built $OUT.tar.gz"
