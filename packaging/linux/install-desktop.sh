#!/usr/bin/env bash
# Installs this portable package's desktop entry and hicolor icons into the
# user data directory so Wayland panels can resolve the window's app id.
#
#   ./install-desktop.sh              # install/refresh the user-level entry
#   ./install-desktop.sh --wait       # same, but queue if another run is active
#   ./install-desktop.sh --uninstall  # remove the user-level entry and icons
#
# If another ChainNote installer (portable or development) holds the lock, this
# script exits immediately with status 75 and changes nothing; the running
# instance finishes the install. `--wait` queues behind it (30s cap) instead.
#
# Wayland has no window-icon protocol: the shell maps the app id `chainnote`
# to `chainnote.desktop`, then looks up `Icon=chainnote` in the icon theme.
# The entry's Exec/TryExec are rewritten to this package's absolute binary
# path, so launching from the app grid does not require `chainnote` on PATH.
# Re-run after moving the extracted folder; --uninstall removes only the
# user-level copy and leaves a system-wide installation untouched.
#
# The icon theme is mirrored from this package's `share/icons/hicolor` instead
# of a size list baked into this script: every render the package ships is
# installed, and --uninstall removes exactly the files that belong to
# `chainnote`, so adding or dropping a size never needs a second edit here.
#
# Re-running is idempotent and two runs at the same time cannot interleave:
# the lock, the atomic (temp + rename) file replacement and the uninstall sweep
# live in `desktop-integration.sh`, shipped next to this script and shared with
# `scripts/install-linux-dev.sh`.

set -euo pipefail

uninstall=0
lock_mode=nowait
for argument in "$@"; do
    case "$argument" in
        --uninstall) uninstall=1 ;;
        --wait) lock_mode=wait ;;
        *)
            echo "unknown argument: $argument" >&2
            exit 2
            ;;
    esac
done

package_dir=$(dirname -- "$(readlink -f -- "$0")")
helper="$package_dir/desktop-integration.sh"
if [ ! -f "$helper" ]; then
    echo "missing desktop integration helper: $helper" >&2
    echo "this folder looks like a partial copy; rebuild it with scripts/package-linux.sh" >&2
    exit 1
fi
# shellcheck source=desktop-integration.sh
. "$helper"

binary="$package_dir/chainnote"
source_entry="$package_dir/share/applications/chainnote.desktop"
source_icons="$package_dir/share/icons/hicolor"

: "${HOME:?HOME is not set}"
data_home=$(chainnote_data_home)
applications="$data_home/applications"
icon_theme="$data_home/icons/hicolor"
entry="$applications/chainnote.desktop"

chainnote_install_trap

if [ "$uninstall" -eq 1 ]; then
    chainnote_acquire_lock "$lock_mode"
    chainnote_remove_desktop_files "$entry" "$icon_theme"
    chainnote_refresh_caches "$applications" "$icon_theme"
    echo "removed the user-level ChainNote desktop entry and icons"
    exit 0
fi

# Validate the copy before touching the user data directory, so a partial folder
# fails with a rebuild hint instead of installing a broken entry.
if [ ! -x "$binary" ]; then
    echo "missing executable: $binary" >&2
    echo "run this script from the extracted ChainNote package" >&2
    exit 1
fi
if [ ! -f "$source_entry" ] || [ ! -d "$source_icons" ]; then
    echo "missing desktop integration files under $package_dir/share" >&2
    echo "this folder looks like a partial copy; rebuild it with scripts/package-linux.sh" >&2
    exit 1
fi
icon_files=$(find "$source_icons" -type f)
if [ -z "$icon_files" ]; then
    echo "no icons under $source_icons" >&2
    echo "this package has no hicolor renders; rebuild it with scripts/package-linux.sh" >&2
    exit 1
fi

# Desktop Entry Exec quoting: wrap the executable in double quotes and escape
# the reserved characters. `%` becomes `%%` because field codes are expanded
# even inside quotes. TryExec is a plain path and is not quoted by the spec.
exec_path=${binary//\\/\\\\}
exec_path=${exec_path//\"/\\\"}
exec_path=${exec_path//\`/\\\`}
exec_path=${exec_path//\$/\\\$}
exec_path=${exec_path//%/%%}

chainnote_acquire_lock "$lock_mode"

while IFS= read -r line || [ -n "$line" ]; do
    case "$line" in
        Exec=*) printf 'Exec="%s" %%F\n' "$exec_path" ;;
        TryExec=*) printf 'TryExec=%s\n' "$binary" ;;
        *) printf '%s\n' "$line" ;;
    esac
done < "$source_entry" | chainnote_atomic_write "$entry" 0644

installed=0
while IFS= read -r file; do
    [ -n "$file" ] || continue
    relative=${file#"$source_icons"/}
    destination="$icon_theme/$relative"
    chainnote_atomic_install "$file" "$destination" 0644
    installed=$((installed + 1))
done <<<"$icon_files"

chainnote_refresh_caches "$applications" "$icon_theme"

echo "Installed the user-level ChainNote desktop entry and icons:"
echo "  entry : $entry"
echo "  icons : $icon_theme ($installed files)"
echo "  binary: $binary"
echo "Re-run this script after moving the package; --uninstall removes them."
