#!/usr/bin/env bash
# Make assets/icon/Tuesday.icns from assets/icon/Tuesday.svg (needs rsvg-convert:
# brew install librsvg). Run after changing the SVG; the .icns is committed.
set -euo pipefail
cd "$(dirname "$0")/.."
src=assets/icon/Tuesday.svg
set_dir=$(mktemp -d)/Tuesday.iconset
mkdir -p "$set_dir"
for size in 16 32 128 256 512; do
  rsvg-convert -w $size -h $size "$src" -o "$set_dir/icon_${size}x${size}.png"
  rsvg-convert -w $((size * 2)) -h $((size * 2)) "$src" -o "$set_dir/icon_${size}x${size}@2x.png"
done
iconutil -c icns "$set_dir" -o assets/icon/Tuesday.icns
echo "Wrote assets/icon/Tuesday.icns"
