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
# the panel/dock can resolve `Icon=chainnote`; see README.md. It also carries
# `AGENTS.md` and the complete `doc/` tree so README links work offline. The
# AppImage already carries the same desktop tree plus `.DirIcon`, but not docs.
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

version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n1)
if [ -z "$version" ]; then
    echo "cannot read version from Cargo.toml" >&2
    exit 1
fi

target=x86_64-unknown-linux-gnu
package="ChainNote-$version-linux-x86_64"
out=dist
stage="$out/$package"
# Must match build.rs `ICON_SIZES` and packaging/icons/*.png.
icon_sizes=(16 24 32 48 64 128 256)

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

echo "==> Staging $stage"
rm -rf "$stage"
# `install -d` pins the mode to 0755; `mkdir` would inherit umask and leak it
# into the archive.
install -d "$stage"
install -m 0755 "$binary" "$stage/chainnote"
install -m 0755 packaging/linux/install-desktop.sh "$stage/install-desktop.sh"
install -m 0755 packaging/linux/uninstall-desktop.sh "$stage/uninstall-desktop.sh"
for document in README.md LICENSE CHANGELOG.md THIRD_PARTY_NOTICES.md; do
    if [ ! -f "$document" ]; then
        echo "missing release document: $document" >&2
        exit 1
    fi
    install -m 0644 "$document" "$stage/$document"
    # Normalise line endings so the archive does not depend on clone settings.
    sed -i 's/
$//' "$stage/$document"
done

# Ship the complete documentation tree so README links and screenshots work
# offline. Normalise modes (the checkout's umask decides them otherwise) while
# keeping the byte-exact evidence fixtures untouched.
if [ ! -d doc ] || [ ! -f AGENTS.md ]; then
    echo "missing documentation: doc/ or AGENTS.md" >&2
    exit 1
fi
cp -a doc "$stage/"
find "$stage/doc" -type d -exec chmod 0755 {} +
find "$stage/doc" -type f -exec chmod 0644 {} +
install -m 0644 AGENTS.md "$stage/AGENTS.md"

# Desktop integration: without this tree a Wayland/X11 panel cannot resolve
# `Icon=chainnote` and falls back to a generic icon.
echo "==> Staging desktop entry and icon theme"
install -d "$stage/share/applications" "$stage/share/icons/hicolor/scalable/apps"
install -m 0644 packaging/linux/chainnote.desktop "$stage/share/applications/chainnote.desktop"
install -m 0644 ui/icon.svg "$stage/share/icons/hicolor/scalable/apps/chainnote.svg"
for size in "${icon_sizes[@]}"; do
    icon_dir="$stage/share/icons/hicolor/${size}x${size}/apps"
    install -d "$icon_dir"
    install -m 0644 "packaging/icons/$size.png" "$icon_dir/chainnote.png"
done

archive="$out/$package.tar.gz"
echo "==> Creating $archive"
rm -f "$archive"
# Same commit must produce the same archive hash on every run: sort entries,
# pin timestamps (matching the Windows script), and record root ownership
# instead of the build user. `--format=gnu` keeps the header layout stable and
# avoids PAX atime/ctime records; gzip stores no mtime for stdin input.
tar -C "$out" \
    --format=gnu \
    --sort=name \
    --mtime='2000-01-01 00:00:00 UTC' \
    --owner=0 --group=0 --numeric-owner \
    -czf "$archive" "$package"

artifacts=("$package.tar.gz")

appimagetool_path="${APPIMAGETOOL:-}"
if [ -z "$appimagetool_path" ] && command -v appimagetool >/dev/null 2>&1; then
    appimagetool_path=$(command -v appimagetool)
fi

if [ -n "$appimagetool_path" ] && [ "${SKIP_APPIMAGE:-0}" != "1" ]; then
    echo "==> Building AppImage with $appimagetool_path"
    appimage="$out/ChainNote-$version-x86_64.AppImage"
    workdir=$(mktemp -d)
    trap 'rm -rf "$workdir"' EXIT
    appdir="$workdir/ChainNote.AppDir"
    install -d "$appdir/usr/bin" "$appdir/usr/share/applications" \
        "$appdir/usr/share/icons/hicolor"
    install -m 0755 "$binary" "$appdir/usr/bin/chainnote"
    install -m 0644 packaging/linux/chainnote.desktop "$appdir/chainnote.desktop"
    install -m 0644 packaging/linux/chainnote.desktop "$appdir/usr/share/applications/chainnote.desktop"
    install -m 0644 packaging/icons/256.png "$appdir/chainnote.png"
    ln -sf chainnote.png "$appdir/.DirIcon"
    for size in "${icon_sizes[@]}"; do
        icon_dir="$appdir/usr/share/icons/hicolor/${size}x${size}/apps"
        install -d "$icon_dir"
        install -m 0644 "packaging/icons/$size.png" "$icon_dir/chainnote.png"
    done
    install -d "$appdir/usr/share/icons/hicolor/scalable/apps"
    install -m 0644 ui/icon.svg "$appdir/usr/share/icons/hicolor/scalable/apps/chainnote.svg"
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

echo ""
echo "Portable package ready:"
for artifact in "${artifacts[@]}"; do
    echo "  $out/$artifact"
done
echo "  $out/SHA256SUMS.txt"
cat "$out/SHA256SUMS.txt"
