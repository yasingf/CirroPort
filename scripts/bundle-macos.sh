#!/bin/sh
# Produce a local ad-hoc signed .app and an executable-preserving test ZIP.
set -eu
cd "$(dirname "$0")/.."

root="${CARGO_TARGET_DIR:-target}"
triple="${1:-$(rustc -vV | awk '/^host:/{print $2}')}"
case "$triple" in
    aarch64-apple-darwin) arch=arm64 ;;
    x86_64-apple-darwin) arch=x86_64 ;;
    *) echo "Build on macOS and pass an Apple Darwin target." >&2; exit 1 ;;
esac
if [ "$#" -gt 0 ]; then
    cargo build --locked --release -p cirroport --target "$triple"
    dest="$root/$triple/release"
else
    cargo build --locked --release -p cirroport
    dest="$root/release"
fi
version=$(awk -F'"' '/^version = / {print $2; exit}' Cargo.toml)
plist=desktop/assets/Info.plist
test "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$plist")" = "${version%%-*}"
lipo "$dest/cirroport" -verify_arch "$arch"
mkdir -p "$root/dist"
stage=$(mktemp -d "$dest/cirroport-bundle.XXXXXXXX")
bundle="$stage/CirroPort.app"
contents="$bundle/Contents"
mkdir -p "$contents/MacOS" "$contents/Resources"
install -m 755 "$dest/cirroport" "$contents/MacOS/cirroport"
cp "$plist" "$contents/"
cp desktop/assets/cirroport.icns LICENSE NOTICE desktop/packaging/guide.txt \
   desktop/assets/LicenseRef-Slint-Royalty-free-2.0.md "$contents/Resources/"
codesign --force --sign - "$bundle"
codesign --verify --strict --verbose=2 "$bundle"
zip="$root/dist/CirroPort-$version-macos-$arch.zip"
ditto -c -k --norsrc --keepParent "$bundle" "$stage/test.zip"
mv -f "$stage/test.zip" "$zip"
# Keep the runnable bundle at the conventional path. Only replace a build of this app.
if [ -e "$dest/CirroPort.app" ]; then
    test "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$dest/CirroPort.app/Contents/Info.plist")" = io.github.yasingf.cirroport
    mv "$dest/CirroPort.app" "$stage/previous.app"
fi
mv "$bundle" "$dest/CirroPort.app"
if [ -d "$stage/previous.app" ]; then
    rm -rf -- "$stage/previous.app"
fi
rmdir "$stage"
shasum -a 256 "$zip"
