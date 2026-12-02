#!/usr/bin/env bash
# Shared desktop-integration helpers for the two installers that write the same
# user-level files:
#
#   packaging/linux/install-desktop.sh  (portable package; shipped next to it)
#   scripts/install-linux-dev.sh        (development build; sources it in place)
#
# Wayland has no window-icon protocol: the shell maps the window's app id
# `chainnote` to `chainnote.desktop`, then looks up `Icon=chainnote` in the icon
# theme. Both installers therefore write `applications/chainnote.desktop` and
# `icons/hicolor/**/apps/chainnote.{png,svg}` under `${XDG_DATA_HOME:-~/.local/share}`;
# the locking, the atomic replacement and the uninstall sweep live here so the two
# scripts cannot drift apart.
#
# Repeated runs are idempotent; a second concurrent run is rejected by default
# (or serialized with `--wait`):
#
# - every writer takes an exclusive `flock` on `<data home>/.chainnote-desktop.lock`.
#   By default a second run finds the lock taken and exits immediately with
#   status 75 (nothing written) instead of queueing a redundant full install;
#   `--wait` opts into queueing (30s cap) for scripted callers.
# - every file is staged as a hidden temp file in the destination directory and
#   renamed into place, so a reader (panel, icon cache, `gtk-update-icon-cache`)
#   sees either the previous file or the complete new one, never a truncated entry;
# - the lock file stays behind on purpose: removing it while holding the lock would
#   let the next process lock a fresh inode, i.e. no lock at all. It is a 0-byte
#   hidden file, not user data.

CHAINNOTE_LOCK_FD=
CHAINNOTE_TEMP_FILES=()

# Prints `${XDG_DATA_HOME:-~/.local/share}`. A relative `XDG_DATA_HOME` is ignored,
# matching the XDG base directory spec and the app's own data directory lookup.
chainnote_data_home() {
    if [ -n "${XDG_DATA_HOME:-}" ]; then
        case "$XDG_DATA_HOME" in
            /*) printf '%s\n' "$XDG_DATA_HOME"; return 0 ;;
        esac
    fi
    printf '%s/.local/share\n' "${HOME:?HOME is not set}"
}

# Removes temp files left by an interrupted run; installers register this trap.
chainnote_cleanup() {
    local file
    if [ "${#CHAINNOTE_TEMP_FILES[@]}" -gt 0 ]; then
        for file in "${CHAINNOTE_TEMP_FILES[@]}"; do
            rm -f -- "$file"
        done
    fi
}

chainnote_install_trap() {
    trap 'chainnote_cleanup' EXIT
}

# Serializes every writer of the user-level entry and the `chainnote.*` icons.
#
#   chainnote_acquire_lock          # default: fail fast, exit 75 if someone holds it
#   chainnote_acquire_lock --wait   # queue behind the other run (30s cap)
#
# `wait` and `nowait` are accepted as aliases because the installers pass their
# parsed `lock_mode` value straight through.
#
# Fail-fast is the default because a second full run would only redo work the
# running instance is already doing (e.g. a double click, or a portable install
# started twice). `--wait` stays available for scripts that must observe the
# installed state when they return.
#
# Without util-linux `flock` (non-Debian hosts) it degrades to the previous
# single-run behaviour instead of failing; the temp+rename writes still apply.
chainnote_acquire_lock() {
    local wait_for_lock=0 data_home lock
    case "${1:-}" in
        --wait | wait) wait_for_lock=1 ;;
        '' | nowait) ;;
        *)
            echo "chainnote_acquire_lock: unknown mode '$1'" >&2
            exit 2
            ;;
    esac
    data_home=$(chainnote_data_home)
    lock="$data_home/.chainnote-desktop.lock"
    mkdir -p -- "$data_home"
    if command -v flock >/dev/null 2>&1; then
        exec {CHAINNOTE_LOCK_FD}>"$lock"
        if [ "$wait_for_lock" -eq 1 ]; then
            if ! flock --timeout 30 "$CHAINNOTE_LOCK_FD"; then
                echo "another ChainNote desktop installation is still running" >&2
                echo "waited 30s for $lock; retry once it has finished" >&2
                exit 75
            fi
        elif ! flock --nonblock "$CHAINNOTE_LOCK_FD"; then
            echo "another ChainNote desktop installation is already running" >&2
            echo "this run changes nothing; re-run once it has finished" >&2
            echo "pass --wait to queue behind it instead" >&2
            exit 75
        fi
    fi
    # Holding the lock means no other installer is mid-write, so any temp file
    # left behind (e.g. a SIGKILLed run) is garbage and can be swept here.
    chainnote_remove_stale_temps "$data_home/applications"
    chainnote_remove_stale_temps "$data_home/icons/hicolor"
}

# `chainnote_remove_stale_temps <directory>`: deletes temp files that only the
# atomic writers above create (`.chainnote.desktop.XXXXXX`, `.chainnote.png.XXXXXX`,
# ...). Only called while holding the lock.
chainnote_remove_stale_temps() {
    local directory=$1 path
    [ -d "$directory" ] || return 0
    while IFS= read -r path; do
        rm -f -- "$path"
    done < <(find "$directory" -type f -name '.chainnote.*.??????')
}

# `chainnote_atomic_write <dest> <mode>`: content from stdin. The destination is
# either the old file or the complete new one, even if this run is interrupted.
chainnote_atomic_write() {
    local destination=$1 mode=$2 directory temp
    directory=$(dirname -- "$destination")
    mkdir -p -- "$directory"
    temp=$(mktemp "$directory/.$(basename -- "$destination").XXXXXX") || return 1
    CHAINNOTE_TEMP_FILES+=("$temp")
    if ! cat >"$temp"; then
        return 1
    fi
    chmod "$mode" "$temp" || return 1
    mv -f -- "$temp" "$destination"
}

# `chainnote_atomic_install <src> <dest> <mode>`: same guarantee as
# `chainnote_atomic_write` for a source file (icons).
chainnote_atomic_install() {
    local source=$1 destination=$2 mode=$3 directory temp
    directory=$(dirname -- "$destination")
    mkdir -p -- "$directory"
    temp=$(mktemp "$directory/.$(basename -- "$destination").XXXXXX") || return 1
    CHAINNOTE_TEMP_FILES+=("$temp")
    install -m "$mode" -- "$source" "$temp" || return 1
    mv -f -- "$temp" "$destination"
}

# Rebuilds the desktop and icon caches once the files are in place. Missing
# tools are not an error: the entry and icons work without them.
chainnote_refresh_caches() {
    local applications=$1 icon_theme=$2
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database "$applications" >/dev/null 2>&1 || true
    fi
    if command -v gtk-update-icon-cache >/dev/null 2>&1 && [ -d "$icon_theme" ]; then
        gtk-update-icon-cache -f -t "$icon_theme" >/dev/null 2>&1 || true
    fi
}

# `chainnote_remove_desktop_files <entry> <icon theme>`: removes exactly what the
# installers create under the user data directory and nothing else.
chainnote_remove_desktop_files() {
    local entry=$1 icon_theme=$2 path
    rm -f -- "$entry"
    if [ -d "$icon_theme" ]; then
        while IFS= read -r path; do
            rm -f -- "$path"
        done < <(find "$icon_theme" -type f \( -name 'chainnote.png' -o -name 'chainnote.svg' \))
    fi
}
