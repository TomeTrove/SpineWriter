#!/usr/bin/env bash
# Builds SpineWriter.app from a release binary, then writes a zip and a dmg of it.
# The app is not signed or notarized: on first launch, open it with right-click > Open.
#
# Usage: packaging/macos/bundle.sh <version> <rust-target> <out-dir>
#   e.g. packaging/macos/bundle.sh 0.1.0 aarch64-apple-darwin dist
set -euo pipefail

version="${1:?version}"
target="${2:?rust target}"
out="${3:?output directory}"

root="$(cd "$(dirname "$0")/../.." && pwd)"
case "${target%%-*}" in
  aarch64) label=arm64 ;;
  x86_64) label=x64 ;;
  *) echo "unknown architecture in $target" >&2; exit 1 ;;
esac
name="SpineWriter-$version-macos-$label"

work="$(mktemp -d)"
app="$work/SpineWriter.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$root/$out"

cp "$root/target/$target/release/spinewriter" "$app/Contents/MacOS/spinewriter"
chmod +x "$app/Contents/MacOS/spinewriter"
cp "$root/target/$target/release/spinewriter-mcp" "$app/Contents/MacOS/spinewriter-mcp"
chmod +x "$app/Contents/MacOS/spinewriter-mcp"
sed "s/@VERSION@/$version/g" "$root/packaging/macos/Info.plist.in" > "$app/Contents/Info.plist"
cp "$root/LICENSE" "$app/Contents/Resources/LICENSE"

# AppIcon.icns from the PNGs in assets/dist (each size and its @2x).
iconset="$work/AppIcon.iconset"
mkdir -p "$iconset"
for s in 16 32 128 256 512; do
  cp "$root/assets/dist/icon-$s.png" "$iconset/icon_${s}x${s}.png"
  cp "$root/assets/dist/icon-$((s * 2)).png" "$iconset/icon_${s}x${s}@2x.png"
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/AppIcon.icns"

(cd "$work" && zip -qr "$root/$out/$name.zip" SpineWriter.app)

stage="$work/dmg"
mkdir -p "$stage"
cp -R "$app" "$stage/"
ln -s /Applications "$stage/Applications"
hdiutil create -quiet -volname SpineWriter -srcfolder "$stage" -ov -format UDZO "$root/$out/$name.dmg"

rm -rf "$work"
echo "wrote $out/$name.zip and $out/$name.dmg"
