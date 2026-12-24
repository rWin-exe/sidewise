#!/usr/bin/env bash
# Builds Sidewise.app for Macs with Apple and with Intel chips. Only works on a Mac.
#
#   packaging/macos/build.sh THIRD-PARTY.txt FOLDER
set -euo pipefail
notices=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
mkdir -p "$2"
app=$(cd "$2" && pwd)/Sidewise.app
cd "$(dirname "$0")/../.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

export MACOSX_DEPLOYMENT_TARGET=11.0
for chip in aarch64 x86_64; do
    cargo build --release --locked --target "$chip-apple-darwin"
done

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
lipo -create -output "$app/Contents/MacOS/sidewise" target/{aarch64,x86_64}-apple-darwin/release/sidewise
sed "s/VERSION/$version/" packaging/macos/Info.plist > "$app/Contents/Info.plist"
cp packaging/icon.icns LICENSE "$notices" "$app/Contents/Resources"
# Apple's chips start nothing that isn't signed. This signature names nobody: it only
# tells that nothing was changed since.
codesign --force --sign - "$app"
