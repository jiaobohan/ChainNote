#!/usr/bin/env bash
# Installs this portable package's desktop entry and hicolor icons into the
# user data directory so Wayland panels can resolve the window's app id.
#
#   ./install-desktop.sh              # install/refresh the user-level entry
#   ./install-desktop.sh --uninstall  # remove the user-level entry and icons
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

set -euo pipefail

uninstall=0
for argument in "$@"; do
    case "$argument" in
        --uninstall) uninstall=1 ;;
        *)
            echo "unknown argument: $argument" >&2
            exit 2
            ;;
    esac
done

package_dir=$(dirname -- "$(readlink -f -- "$0")")
binary="$package_dir/chainnote"
source_entry="$package_dir/share/applications/chainnote.desktop"
source_icons="$package_dir/share/icons/hicolor"

: "${HOME:?HOME is not set}"
data_home=${XDG_DATA_HOME:-}
case "$data_home" in
    /*) ;;
    *) data_home="$HOME/.local/share" ;;
esac
applications="$data_home/applications"
icon_theme="$data_home/icons/hicolor"
entry="$applications/chainnote.desktop"

refresh_caches() {
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database "$applications" >/dev/null 2>&1 || true
    fi
    if command -v gtk-update-icon-cache >/dev/null 2>&1; then
        gtk-update-icon-cache -f -t "$icon_theme" >/dev/null 2>&1 || true
    fi
}

if [ "$uninstall" -eq 1 ]; then
    rm -f -- "$entry"
    if [ -d "$icon_theme" ]; then
        while IFS= read -r path; do
            rm -f -- "$path"
        done < <(find "$icon_theme" -type f \( -name 'chainnote.png' -o -name 'chainnote.svg' \))
    fi
    refresh_caches
    echo "removed the user-level ChainNote desktop entry and icons"
    exit 0
fi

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

mkdir -p "$applications"
while IFS= read -r line || [ -n "$line" ]; do
    case "$line" in
        Exec=*) printf 'Exec="%s" %%F\n' "$exec_path" ;;
        TryExec=*) printf 'TryExec=%s\n' "$binary" ;;
        *) printf '%s\n' "$line" ;;
    esac
done < "$source_entry" > "$entry"
chmod 0644 "$entry"

installed=0
while IFS= read -r file; do
    [ -n "$file" ] || continue
    relative=${file#"$source_icons"/}
    destination="$icon_theme/$relative"
    mkdir -p -- "$(dirname -- "$destination")"
    install -m 0644 -- "$file" "$destination"
    installed=$((installed + 1))
done <<<"$icon_files"

refresh_caches

echo "Installed the user-level ChainNote desktop entry and icons:"
echo "  entry : $entry"
echo "  icons : $icon_theme ($installed files)"
echo "  binary: $binary"
echo "Re-run this script after moving the package; --uninstall removes them."
