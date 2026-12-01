#!/usr/bin/env bash
# Regenerates the per-size PNGs used by the Linux icon theme and by Slint's
# window icon on Linux/macOS:
#
#   packaging/icons/<size>.png   one native render per size listed in
#                                packaging/icons/sizes.txt (16-256 today)
#   ui/icon.png                  byte copy of packaging/icons/256.png
#
#   scripts/gen-icon.sh
#
# The Windows chainnote.ico must be rebuilt on Windows afterwards:
#
#   powershell -ExecutionPolicy Bypass -File scripts/gen-icon.ps1
#
# Requires rsvg-convert (librsvg2-bin) or Inkscape. Every size is rendered from
# ui/icon.svg at its own resolution instead of downscaling one large bitmap, so
# the set matches what gen-icon.ps1 packs into the .ico. Starting a new size is
# one edit to packaging/icons/sizes.txt: build.rs, the packaging scripts and
# tests/m9_icons.rs all read that manifest.

set -euo pipefail
cd "$(dirname "$0")/.."

icon_dir=packaging/icons
manifest="$icon_dir/sizes.txt"
if [ ! -f "$manifest" ]; then
    echo "missing icon size manifest: $manifest" >&2
    exit 1
fi
mapfile -t sizes < "$manifest"
if [ "${#sizes[@]}" -eq 0 ]; then
    echo "$manifest lists no icon sizes" >&2
    exit 1
fi

if command -v rsvg-convert >/dev/null 2>&1; then
    render() { rsvg-convert --width "$1" --height "$1" --output "$2" ui/icon.svg; }
elif command -v inkscape >/dev/null 2>&1; then
    render() {
        inkscape ui/icon.svg --export-type=png --export-filename="$2" \
            --export-width="$1" --export-height="$1" >/dev/null 2>&1
    }
else
    echo "need rsvg-convert (librsvg2-bin) or inkscape on PATH" >&2
    exit 1
fi

mkdir -p "$icon_dir"
for size in "${sizes[@]}"; do
    render "$size" "$icon_dir/$size.png"
    echo "wrote $icon_dir/$size.png"
done

cp "$icon_dir/256.png" ui/icon.png
echo "wrote ui/icon.png"
echo "note: rebuild packaging/windows/chainnote.ico on Windows with scripts/gen-icon.ps1"
