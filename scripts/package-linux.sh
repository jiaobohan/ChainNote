#!/usr/bin/env bash
# Builds the Linux x64 portable package:
#
#   dist/ChainNote-<version>-linux-x86_64/            unpacked portable folder
#   dist/ChainNote-<version>-linux-x86_64.tar.gz      redistributable archive
#   dist/ChainNote-<version>-x86_64.AppImage          when appimagetool is available
#   dist/SHA256SUMS.txt                              checksums
#
# The package ships the desktop entry and every icon size in `share/`, plus
# `install-desktop.sh`/`uninstall-desktop.sh`: the installer copies that tree
# into the user data directory and points the entry at the extracted binary, so
# the panel/dock can resolve `Icon=chainnote`; see README.md. Both installers get
# their locking, atomic replacement and uninstall sweep from the shipped
# `desktop-integration.sh` (also used by `scripts/install-linux-dev.sh`). The
# portable folder also carries the user-facing documents listed in
# `packaging/docs.txt` (the manifest shared with the Windows packager and
# `tests/m9_package_docs.rs`) so README links and screenshots work offline;
# developer docs stay in the repository. The AppImage carries the desktop tree
# plus `.DirIcon` only, without documents.
#
# Icon sizes come from `packaging/icons/sizes.txt` (the manifest shared with
# build.rs, `scripts/gen-icon.*` and `tests/m9_icons.rs`); the installer mirrors
# whatever ships in `share/`, so nothing needs a second size list.
#
# Staging happens in a temporary directory and the archive is content-checked
# before anything is published to `dist/`: an interrupted run never leaves a
# half-populated folder next to an older archive and checksum file that still
# verifies.
#
#   scripts/package-linux.sh [--skip-checks]
#
# Build on Debian 13 x86_64, the only supported Linux platform. The binary
# advertises a glibc 2.35+ floor; other distributions are not supported even
# when the loader accepts the binary. Install appimagetool
# from https://github.com/AppImage/appimagetool/releases and put it on PATH to
# get the AppImage; set SKIP_APPIMAGE=1 to skip it explicitly.

set -euo pipefail
cd "$(dirname "$0")/.."

skip_checks=0
for argument in "$@"; do
    case "$argument" in
        --skip-checks) skip_checks=1 ;;
        *)
            echo "unknown argument: $argument" >&2
            exit 2
            ;;
    esac
done

# Archive timestamps follow HEAD's committer date so rebuilding the same commit
# keeps the same SHA-256. A dirty tree still uses HEAD because a published
# package must be rebuilt from the release commit; if Git is missing or the
# commit date cannot be read, fall back to the current time (the run is then no
# longer reproducible).
current_archive_epoch() {
    local now
    now=$(date +%s)
    echo $((now - now % 2))
}

resolve_archive_epoch() {
    if ! command -v git >/dev/null 2>&1; then
        echo "warning: git was not found; using the current time for archive timestamps" >&2
        current_archive_epoch
        return
    fi
    local commit_epoch
    if ! commit_epoch=$(git log -1 --format=%ct 2>/dev/null); then
        echo "warning: cannot read HEAD commit date; using the current time for archive timestamps" >&2
        current_archive_epoch
        return
    fi
    case "$commit_epoch" in
        '' | *[!0-9]*)
            echo "warning: HEAD commit date '$commit_epoch' is not a Unix timestamp; using the current time" >&2
            current_archive_epoch
            return
            ;;
    esac
    # ZIP's DOS timestamp cannot represent dates outside 1980-2107; keep the
    # same window on both packagers so their timestamps agree.
    if [ "$commit_epoch" -lt 315532800 ] || [ "$commit_epoch" -gt 4354819199 ]; then
        echo "warning: HEAD commit date $commit_epoch is outside the ZIP range 1980-2107; using the current time" >&2
        current_archive_epoch
        return
    fi
    local dirty
    if ! dirty=$(git status --porcelain 2>/dev/null); then
        echo "warning: cannot check the working tree; using the current time for archive timestamps" >&2
        current_archive_epoch
        return
    fi
    if [ -n "$dirty" ]; then
        echo "warning: working tree has uncommitted changes; archive timestamps come from HEAD. Rebuild from the release commit before publishing." >&2
    fi
    # DOS has a 2-second resolution; truncating here keeps ZIP and tar in step.
    echo $((commit_epoch - commit_epoch % 2))
}

version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n1)
if [ -z "$version" ]; then
    echo "cannot read version from Cargo.toml" >&2
    exit 1
fi

target=x86_64-unknown-linux-gnu
package="ChainNote-$version-linux-x86_64"
out=dist
manifest=packaging/icons/sizes.txt

if [ "$skip_checks" -eq 0 ]; then
    scripts/check.sh
fi

echo "==> Building $package ($target)"
cargo build --release --target "$target" --bin chainnote

binary="target/$target/release/chainnote"
if [ ! -x "$binary" ]; then
    echo "expected binary not found: $binary" >&2
    exit 1
fi

if [ ! -f "$manifest" ]; then
    echo "missing icon size manifest: $manifest" >&2
    exit 1
fi
mapfile -t icon_sizes < "$manifest"
if [ "${#icon_sizes[@]}" -eq 0 ]; then
    echo "$manifest lists no icon sizes" >&2
    exit 1
fi
for size in "${icon_sizes[@]}"; do
    case "$size" in
        '' | *[!0-9]*)
            echo "$manifest: '$size' is not a size" >&2
            exit 1
            ;;
    esac
done

# Copies the PNG renders listed in the manifest plus the scalable SVG into
# `<dest>/<size>x<size>/apps`, so the portable folder and the AppImage share one
# staging loop and can never disagree about the shipped sizes.
install_hicolor_icons() {
    local dest=$1 size directory
    for size in "${icon_sizes[@]}"; do
        directory="$dest/${size}x${size}/apps"
        install -d "$directory"
        install -m 0644 "packaging/icons/$size.png" "$directory/chainnote.png"
    done
    install -d "$dest/scalable/apps"
    install -m 0644 ui/icon.svg "$dest/scalable/apps/chainnote.svg"
}

# Old artifacts go away only after the build succeeded, so a compile error keeps
# the previous release intact; a broken staging run must not leave a usable
# looking folder or a checksum file that no longer matches it.
mkdir -p "$out"
rm -rf -- "$out/$package"
rm -f -- "$out/$package.tar.gz" "$out/ChainNote-$version-x86_64.AppImage" \
    "$out/SHA256SUMS.txt"

work=""
appimage_work=""
published=0
cleanup() {
    if [ -n "$work" ]; then
        rm -rf -- "$work"
    fi
    if [ -n "$appimage_work" ]; then
        rm -rf -- "$appimage_work"
    fi
    if [ "$published" -eq 0 ]; then
        rm -rf -- "$out/$package"
        rm -f -- "$out/$package.tar.gz" "$out/ChainNote-$version-x86_64.AppImage" \
            "$out/SHA256SUMS.txt"
    fi
}
trap cleanup EXIT

work=$(mktemp -d "$out/.staging.XXXXXX")
stage="$work/$package"

echo "==> Staging $stage"
install -d "$stage"
install -m 0755 "$binary" "$stage/chainnote"
install -m 0755 packaging/linux/install-desktop.sh "$stage/install-desktop.sh"
install -m 0755 packaging/linux/uninstall-desktop.sh "$stage/uninstall-desktop.sh"
install -m 0644 packaging/linux/desktop-integration.sh "$stage/desktop-integration.sh"
# Ship exactly the user-facing documents listed in `packaging/docs.txt`, so the
# package cannot drift from the set `tests/m9_package_docs.rs` checks README
# links against. Developer docs (AGENTS.md, roadmap, ADRs, evidence, milestones)
# stay out of the package on purpose.
docs_manifest=packaging/docs.txt
if [ ! -f "$docs_manifest" ]; then
    echo "missing documentation manifest: $docs_manifest" >&2
    exit 1
fi
mapfile -t documents < <(sed -e 's/[[:space:]]*$//' "$docs_manifest" | grep -v '^#' | grep -v '^$')
if [ "${#documents[@]}" -eq 0 ]; then
    echo "$docs_manifest lists no documents" >&2
    exit 1
fi
for document in "${documents[@]}"; do
    case "$document" in
        /* | ../* | */../*)
            echo "$docs_manifest: '$document' must stay inside the repository" >&2
            exit 1
            ;;
    esac
    if [ ! -f "$document" ]; then
        echo "missing packaged document: $document" >&2
        exit 1
    fi
    install -D -m 0644 "$document" "$stage/$document"
    # Binary assets keep their bytes; text documents shed CRLF so the archive
    # does not depend on the checkout's line-ending settings.
    case "$document" in
        *.png) ;;
        *) sed -i 's/\r$//' "$stage/$document" ;;
    esac
done
# Normalise directory modes (the checkout's umask decides them otherwise).
find "$stage" -type d -exec chmod 0755 {} +

# Desktop integration: without this tree a Wayland/X11 panel cannot resolve
# `Icon=chainnote` and falls back to a generic icon.
echo "==> Staging desktop entry and icon theme"
install -d "$stage/share/applications"
install -m 0644 packaging/linux/chainnote.desktop "$stage/share/applications/chainnote.desktop"
install_hicolor_icons "$stage/share/icons/hicolor"

archive_epoch=$(resolve_archive_epoch)

# The unpacked folder is published too; give it the same timestamps as the tar
# entries so users see one consistent date.
find "$stage" -exec touch -h -d "@$archive_epoch" {} +

archive="$out/$package.tar.gz"
echo "==> Creating $archive"
rm -f "$archive"
# Same commit must produce the same archive hash on every run: sort entries,
# use the same HEAD timestamp as the Windows script, and record root ownership
# instead of the build user. `--format=gnu` keeps the header layout stable and
# avoids PAX atime/ctime records; gzip stores no mtime for stdin input.
tar -C "$work" \
    --format=gnu \
    --sort=name \
    --mtime="@$archive_epoch" \
    --owner=0 --group=0 --numeric-owner \
    -czf "$archive" "$package"

# The unpacked folder used to be shipped without this check, so a staging bug
# only surfaced later as "missing desktop integration files" from the installer.
echo "==> Verifying $archive"
required=(
    "$package/chainnote"
    "$package/install-desktop.sh"
    "$package/uninstall-desktop.sh"
    "$package/desktop-integration.sh"
    "$package/share/applications/chainnote.desktop"
    "$package/share/icons/hicolor/scalable/apps/chainnote.svg"
)
for document in "${documents[@]}"; do
    required+=("$package/$document")
done
for size in "${icon_sizes[@]}"; do
    required+=("$package/share/icons/hicolor/${size}x${size}/apps/chainnote.png")
done
listing=$(tar tzf "$archive")
missing=0
for path in "${required[@]}"; do
    if ! grep -qxF -- "$path" <<<"$listing"; then
        echo "missing from $archive: $path" >&2
        missing=1
    fi
done
if [ "$missing" -ne 0 ]; then
    exit 1
fi
echo "    ${#required[@]} required entries present"

# The archive must carry the manifest documents and nothing else from `doc/`:
# a stale recursive copy or a newly added developer document would otherwise
# ship silently.
expected_docs=$(printf '%s\n' "${documents[@]}" | grep '^doc/' | sed "s|^|$package/|" | sort || true)
actual_docs=$(grep -F -- "$package/doc/" <<<"$listing" | grep -v '/$' | sort || true)
if [ "$actual_docs" != "$expected_docs" ]; then
    echo "doc/ in $archive does not match $docs_manifest:" >&2
    diff <(printf '%s\n' "$expected_docs") <(printf '%s\n' "$actual_docs") >&2 || true
    exit 1
fi
if grep -qxF -- "$package/AGENTS.md" <<<"$listing"; then
    echo "developer document leaked into $archive: $package/AGENTS.md" >&2
    exit 1
fi
echo "    doc/ matches $docs_manifest (${#documents[@]} documents)"

mv -- "$stage" "$out/$package"

artifacts=("$package.tar.gz")

appimagetool_path="${APPIMAGETOOL:-}"
if [ -z "$appimagetool_path" ] && command -v appimagetool >/dev/null 2>&1; then
    appimagetool_path=$(command -v appimagetool)
fi

if [ -n "$appimagetool_path" ] && [ "${SKIP_APPIMAGE:-0}" != "1" ]; then
    echo "==> Building AppImage with $appimagetool_path"
    appimage="$out/ChainNote-$version-x86_64.AppImage"
    appimage_work=$(mktemp -d)
    appdir="$appimage_work/ChainNote.AppDir"
    install -d "$appdir/usr/bin" "$appdir/usr/share/applications"
    install -m 0755 "$binary" "$appdir/usr/bin/chainnote"
    install -m 0644 packaging/linux/chainnote.desktop "$appdir/chainnote.desktop"
    install -m 0644 packaging/linux/chainnote.desktop \
        "$appdir/usr/share/applications/chainnote.desktop"
    install -m 0644 packaging/icons/256.png "$appdir/chainnote.png"
    ln -sf chainnote.png "$appdir/.DirIcon"
    install_hicolor_icons "$appdir/usr/share/icons/hicolor"
    cat > "$appdir/AppRun" <<'APPRUN'
#!/bin/sh
HERE=$(dirname "$(readlink -f "$0")")
exec "$HERE/usr/bin/chainnote" "$@"
APPRUN
    chmod 0755 "$appdir/AppRun"
    rm -f "$appimage"
    ARCH=x86_64 "$appimagetool_path" --no-appstream "$appdir" "$appimage"
    chmod 0755 "$appimage"
    artifacts+=("ChainNote-$version-x86_64.AppImage")
else
    echo "note: appimagetool not found, skipping AppImage (set APPIMAGETOOL=/path/to/appimagetool)"
fi

echo "==> Writing checksums"
(
    cd "$out"
    sha256sum "${artifacts[@]}" > SHA256SUMS.txt
)

published=1

echo ""
echo "Portable package ready:"
for artifact in "${artifacts[@]}"; do
    echo "  $out/$artifact"
done
echo "  $out/SHA256SUMS.txt"
cat "$out/SHA256SUMS.txt"
