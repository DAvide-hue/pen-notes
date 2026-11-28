#!/bin/sh
# Builds Pen Notes for Windows (64-bit PC) into dist/pen-notes-windows-x86_64.zip, cross-compiled
# from a Mac or Linux with zig:
#   rustup target add x86_64-pc-windows-gnu
#   brew install zig && cargo install cargo-zigbuild --locked
# (On Windows itself, `cargo build --release` makes target\release\pen_notes.exe.)
# Usage: sh make-windows.sh
set -e
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"
# The programs don't carry this computer's folder names (they would show the user name).
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=~"

T=x86_64-pc-windows-gnu
cargo zigbuild --release --target "$T"

OUT=dist/pen-notes-windows-x86_64
rm -rf "$OUT" "$OUT.zip"
mkdir -p "$OUT"
cp "target/$T/release/pen_notes.exe" "$OUT/Pen Notes.exe"
cp README.md LICENSE "$OUT/"
(cd dist && zip -qr "$(basename "$OUT").zip" "$(basename "$OUT")")
echo "Built $OUT.zip"
