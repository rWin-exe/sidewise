#!/usr/bin/env bash
# Builds Sidewise.app for Macs with Apple and with Intel chips and packs it into a
# disk image. Only works on a Mac.
#
#   packaging/macos/build.sh THIRD-PARTY.txt FOLDER
set -euo pipefail
notices=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
mkdir -p "$2"
out=$(cd "$2" && pwd)
cd "$(dirname "$0")/../.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

export MACOSX_DEPLOYMENT_TARGET=11.0
for chip in aarch64 x86_64; do
    cargo build --release --locked --target "$chip-apple-darwin"
done

app=$work/image/Sidewise.app/Contents
mkdir -p "$app/MacOS" "$app/Resources"
lipo -create -output "$app/MacOS/sidewise" target/{aarch64,x86_64}-apple-darwin/release/sidewise
sed "s/VERSION/$version/" packaging/macos/Info.plist > "$app/Info.plist"
cp packaging/icon.icns LICENSE "$notices" "$app/Resources"
# Apple's chips start nothing that isn't signed. This signature names nobody: it
# only tells that nothing was changed since.
codesign --force --sign - "$work/image/Sidewise.app"
ln -s /Applications "$work/image/Applications"

image=$out/Sidewise-$version-macos.dmg
# The system's virus scanner sometimes still holds the files.
for _ in 1 2 3 4 5; do
    hdiutil create -volname Sidewise -srcfolder "$work/image" -format UDZO -ov "$image" && break
    sleep 5
done
test -s "$image"
ls -l "$out"
