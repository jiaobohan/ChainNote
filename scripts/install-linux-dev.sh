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
#   scripts/install-linux-dev.sh --wait         # queue if another install is active
#   scripts/install-linux-dev.sh --uninstall    # remove the user-level entry+icons
#
# When a portable installer (or another dev install) holds the lock, this script
# exits immediately with status 75 and changes nothing; the running instance
# finishes the job. Pass `--wait` to queue behind it (30s cap) instead.
#
# Re-run after moving the checkout. The entry lives in the user data directory,
# so it shadows a system-wide installation without touching it; --uninstall
# removes only the user-level copy.
#
# The entry is derived from `packaging/linux/chainnote.desktop` (the file that
# portable packages ship) and the icons from `packaging/icons/sizes.txt`, so the
# dev install cannot drift from the packaged one. Locking, atomic replacement
# and the uninstall sweep come from `packaging/linux/desktop-integration.sh`,
# the same file the packaged installer uses: a dev install and a portable
# install can be started at the same time without interleaving writes.

set -euo pipefail
cd "$(dirname "$0")/.."

profile=debug
uninstall=0
lock_mode=nowait
for argument in "$@"; do
    case "$argument" in
        --release) profile=release ;;
        --debug) profile=debug ;;
        --uninstall) uninstall=1 ;;
        --wait) lock_mode=wait ;;
        *)
            echo "unknown argument: $argument" >&2
            exit 2
            ;;
    esac
done

manifest=packaging/icons/sizes.txt
if [ ! -f "$manifest" ]; then
    echo "missing icon size manifest: $manifest" >&2
    exit 1
fi
mapfile -t sizes < "$manifest"
if [ "${#sizes[@]}" -eq 0 ]; then
    echo "$manifest lists no icon sizes" >&2
    exit 1
fi

helper=packaging/linux/desktop-integration.sh
if [ ! -f "$helper" ]; then
    echo "missing desktop integration helper: $helper" >&2
    exit 1
fi
# shellcheck source=packaging/linux/desktop-integration.sh
. "$helper"

: "${HOME:?HOME is not set}"
data_home=$(chainnote_data_home)
applications="$data_home/applications"
icons="$data_home/icons/hicolor"
entry="$applications/chainnote.desktop"

chainnote_install_trap

if [ "$uninstall" -eq 1 ]; then
    chainnote_acquire_lock "$lock_mode"
    chainnote_remove_desktop_files "$entry" "$icons"
    chainnote_refresh_caches "$applications" "$icons"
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

# Escape the characters that are special in a sed replacement.
escape_for_sed() {
    printf '%s' "$1" | sed -e 's/[\\|&]/\\&/g'
}

chainnote_acquire_lock "$lock_mode"

echo "==> Installing desktop entry for $binary"
exec_path=$(escape_for_sed "$binary")
sed -e 's|^Name=.*|Name=ChainNote (dev)|' \
    -e 's|^Comment=.*|Comment=Local-first Markdown editor (development build)|' \
    -e "s|^Exec=.*|Exec=\"$exec_path\" %F|" \
    -e "s|^TryExec=.*|TryExec=$exec_path|" \
    packaging/linux/chainnote.desktop | chainnote_atomic_write "$entry" 0644

echo "==> Installing hicolor icons under $icons"
for size in "${sizes[@]}"; do
    chainnote_atomic_install "packaging/icons/$size.png" \
        "$icons/${size}x${size}/apps/chainnote.png" 0644
done
chainnote_atomic_install ui/icon.svg "$icons/scalable/apps/chainnote.svg" 0644

chainnote_refresh_caches "$applications" "$icons"

echo ""
echo "Installed. Panels and docks now resolve app id 'chainnote' to:"
echo "  $entry"
echo ""
echo "Run the app with 'cargo run' (or launch 'ChainNote (dev)' from the app grid)."
echo "If the old icon is still cached, log out/in or restart the shell."
