#!/usr/bin/env bash
# Packages the Linux x64 release binary as a .tar.gz and, when appimagetool is on PATH,
# as an AppImage. The .deb is made separately by cargo-deb (see the release workflow).
#
# Usage: packaging/linux/package.sh <version> <out-dir>
set -euo pipefail

version="${1:?version}"
out="${2:?output directory}"

root="$(cd "$(dirname "$0")/../.." && pwd)"
target=x86_64-unknown-linux-gnu
bin="$root/target/$target/release/spinewriter"
name="SpineWriter-$version-linux-x64"
mkdir -p "$root/$out"

# Portable archive: the binary, license, desktop entry and icon in one folder.
work="$(mktemp -d)"
stage="$work/$name"
mkdir -p "$stage"
cp "$bin" "$stage/spinewriter"
cp "$root/target/$target/release/spinewriter-mcp" "$stage/spinewriter-mcp"
cp "$root/LICENSE" "$root/packaging/linux/spinewriter.desktop" "$stage/"
cp "$root/assets/dist/icon-256.png" "$stage/spinewriter.png"
tar -C "$work" -czf "$root/$out/$name.tar.gz" "$name"

# AppImage: only when appimagetool is installed (the release workflow installs it).
if command -v appimagetool >/dev/null 2>&1; then
  appdir="$work/SpineWriter.AppDir"
  mkdir -p "$appdir/usr/bin"
  cp "$bin" "$appdir/usr/bin/spinewriter"
  cp "$root/target/$target/release/spinewriter-mcp" "$appdir/usr/bin/spinewriter-mcp"
  cp "$root/packaging/linux/spinewriter.desktop" "$root/assets/dist/icon-256.png" "$appdir/"
  mv "$appdir/icon-256.png" "$appdir/spinewriter.png"
  cat > "$appdir/AppRun" <<'EOF'
#!/bin/sh
exec "$(dirname "$(readlink -f "$0")")/usr/bin/spinewriter" "$@"
EOF
  chmod +x "$appdir/AppRun"
  ARCH=x86_64 appimagetool --appimage-extract-and-run "$appdir" "$root/$out/$name.AppImage"
else
  echo "appimagetool not found; skipping the AppImage" >&2
fi

rm -rf "$work"
echo "wrote $out/$name.tar.gz"
