#!/bin/sh
# Build a local unsigned application bundle on macOS.
set -eu
cd "$(dirname "$0")/.."
cargo build --locked --release -p cirroport
dest="${CARGO_TARGET_DIR:-target}/release"
app="$dest/CirroPort.app/Contents"
mkdir -p "$app/MacOS" "$app/Resources"
cp "$dest/cirroport" "$app/MacOS/"
cp desktop/assets/Info.plist "$app/"
cp desktop/assets/cirroport.icns LICENSE NOTICE "$app/Resources/"
codesign --force --sign - "$dest/CirroPort.app"
