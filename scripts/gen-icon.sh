#!/usr/bin/env bash
# Regenerates the per-size PNGs used by the Linux icon theme and by Slint's
# window icon on Linux/macOS:
#
#   packaging/icons/<size>.png   16/24/32/48/64/128/256, rendered natively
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
# the set matches what gen-icon.ps1 packs into the .ico.

set -euo pipefail
cd "$(dirname "$0")/.."

sizes=(16 24 32 48 64 128 256)
icon_dir=packaging/icons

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
