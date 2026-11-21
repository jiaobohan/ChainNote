#!/usr/bin/env bash
# Installs a per-user desktop entry and icon theme so a development build shows
# the ChainNote icon in the dock/panel.
#
# Wayland has no window-icon protocol: the shell resolves the window's app id
# (`chainnote`, set by the app) to `chainnote.desktop`, then looks up
# `Icon=chainnote` in the icon theme. `cargo run` does not install either, which
# is why the panel falls back to a generic icon.
#
#   scripts/install-linux-dev.sh                # entry -> target/debug/chainnote
#   scripts/install-linux-dev.sh --release      # entry -> target/release/chainnote
#   scripts/install-linux-dev.sh --uninstall    # remove the user-level entry+icons
#
# Re-run after moving the checkout. The entry lives in the user data directory,
# so it shadows a system-wide installation without touching it; --uninstall
# removes only the user-level copy.

set -euo pipefail
cd "$(dirname "$0")/.."

sizes=(16 24 32 48 64 128 256)
profile=debug
uninstall=0
for argument in "$@"; do
    case "$argument" in
        --release) profile=release ;;
        --debug) profile=debug ;;
        --uninstall) uninstall=1 ;;
        *)
            echo "unknown argument: $argument" >&2
            exit 2
            ;;
    esac
done

data_home=${XDG_DATA_HOME:-$HOME/.local/share}
applications="$data_home/applications"
icons="$data_home/icons/hicolor"
entry="$applications/chainnote.desktop"

refresh_caches() {
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database "$applications" >/dev/null 2>&1 || true
    fi
    if command -v gtk-update-icon-cache >/dev/null 2>&1; then
        gtk-update-icon-cache -f -t "$icons" >/dev/null 2>&1 || true
    fi
}

if [ "$uninstall" -eq 1 ]; then
    rm -f "$entry"
    for size in "${sizes[@]}"; do
        rm -f "$icons/${size}x${size}/apps/chainnote.png"
    done
    rm -f "$icons/scalable/apps/chainnote.svg"
    refresh_caches
    echo "removed the ChainNote development desktop entry and icons"
    exit 0
fi

binary="$PWD/target/$profile/chainnote"
if [ ! -x "$binary" ]; then
    if [ "$profile" = release ]; then
        hint="cargo build --release"
    else
        hint="cargo build"
    fi
    echo "missing $binary; run '$hint' first" >&2
    exit 1
fi

echo "==> Installing desktop entry for $binary"
mkdir -p "$applications"
cat > "$entry" <<EOF
[Desktop Entry]
Type=Application
Name=ChainNote (dev)
GenericName=Markdown Editor
Comment=Local-first Markdown editor (development build)
Exec="$binary" %F
Icon=chainnote
StartupWMClass=chainnote
Terminal=false
Categories=Office;TextEditor;
Keywords=markdown;editor;notes;
MimeType=text/markdown;
StartupNotify=true
EOF

echo "==> Installing hicolor icons under $icons"
for size in "${sizes[@]}"; do
    directory="$icons/${size}x${size}/apps"
    mkdir -p "$directory"
    install -m 0644 "packaging/icons/$size.png" "$directory/chainnote.png"
done
mkdir -p "$icons/scalable/apps"
install -m 0644 ui/icon.svg "$icons/scalable/apps/chainnote.svg"

refresh_caches

echo ""
echo "Installed. Panels and docks now resolve app id 'chainnote' to:"
echo "  $entry"
echo ""
echo "Run the app with 'cargo run' (or launch 'ChainNote (dev)' from the app grid)."
echo "If the old icon is still cached, log out/in or restart the shell."
