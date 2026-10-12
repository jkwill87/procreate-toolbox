#!/usr/bin/env bash
# Regenerates the committed app icons from assets/app-icon/icon.svg.
# Needs rsvg-convert (brew install librsvg) and macOS iconutil.
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
src="$root/assets/app-icon/icon.svg"
out="$root/assets/app-icon"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

iconset="$work/icon.iconset"
mkdir -p "$iconset"
for size in 16 32 128 256 512; do
  rsvg-convert -w "$size" -h "$size" "$src" -o "$iconset/icon_${size}x${size}.png"
  rsvg-convert -w $((size * 2)) -h $((size * 2)) "$src" -o "$iconset/icon_${size}x${size}@2x.png"
done
iconutil -c icns "$iconset" -o "$out/icon.icns"
rsvg-convert -w 256 -h 256 "$src" -o "$out/icon-256.png"
rsvg-convert -w 1024 -h 1024 "$src" -o "$out/icon-1024.png"
echo "Wrote $out/icon.icns, icon-256.png and icon-1024.png"
