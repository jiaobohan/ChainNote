#!/usr/bin/env bash
# Capture the active window on the current Linux desktop for UI evidence.
#
# Replaces spikes/capture-window.ps1 on the current development platform
# (Debian 13 / KDE Wayland). The output path is relative to the caller's
# working directory. A delay lets you focus the target window before capture.
#
# Usage: scripts/capture-window.sh OUTPUT.png [DELAY_MS]
#
# Backends: KDE Spectacle, GNOME Screenshot, X11 ImageMagick import.
set -euo pipefail

output=${1:?usage: capture-window.sh OUTPUT.png [DELAY_MS]}
delay_ms=${2:-1500}

if ! [[ $delay_ms =~ ^[0-9]+$ ]]; then
    echo "DELAY_MS must be a non-negative integer" >&2
    exit 2
fi

mkdir -p "$(dirname -- "$output")"

if command -v spectacle >/dev/null 2>&1; then
    echo "capturing the active window in ${delay_ms} ms; focus it now" >&2
    spectacle --activewindow --background --nonotify \
        --delay "$delay_ms" --output "$output"
elif command -v gnome-screenshot >/dev/null 2>&1; then
    delay_s=$(((delay_ms + 999) / 1000))
    echo "capturing the active window in ${delay_s} s; focus it now" >&2
    gnome-screenshot --window --delay "$delay_s" --file "$output"
elif command -v import >/dev/null 2>&1 && [ -n "${DISPLAY:-}" ]; then
    window=""
    if command -v xdotool >/dev/null 2>&1; then
        window=$(xdotool getactivewindow 2>/dev/null || true)
    fi
    if [ -n "$window" ]; then
        import -window "$window" "$output"
    else
        echo "xdotool not found; capturing the whole X11 root window" >&2
        import -window root "$output"
    fi
else
    echo "no supported screenshot tool found (spectacle, gnome-screenshot, ImageMagick import)" >&2
    exit 1
fi

if [ ! -s "$output" ]; then
    echo "screenshot was not written: $output" >&2
    exit 1
fi

echo "saved $output"
