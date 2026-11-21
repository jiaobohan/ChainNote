#!/usr/bin/env bash
# Builds the Linux x64 portable package:
#
#   dist/ChainNote-<version>-linux-x86_64/            unpacked portable folder
#   dist/ChainNote-<version>-linux-x86_64.tar.gz      redistributable archive
#   dist/ChainNote-<version>-x86_64.AppImage          when appimagetool is available
#   dist/SHA256SUMS.txt                              checksums
#
# The package ships the desktop entry and every icon size in `share/`. Copy
# `share/*` into `~/.local/share` so the panel/dock can resolve `Icon=chainnote`;
# see README.md. The AppImage already carries the same tree plus `.DirIcon`.
#
#   scripts/package-linux.sh [--skip-checks]
#
# Build on the oldest supported distribution (Ubuntu 22.04 baseline) so the
# glibc requirement matches what the packages advertise. Install appimagetool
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
mkdir -p "$stage"
install -m 0755 "$binary" "$stage/chainnote"
for document in README.md LICENSE CHANGELOG.md THIRD_PARTY_NOTICES.md; do
    if [ ! -f "$document" ]; then
        echo "missing release document: $document" >&2
        exit 1
    fi
    install -m 0644 "$document" "$stage/$document"
    # Normalise line endings so the archive does not depend on clone settings.
    sed -i 's/$//' "$stage/$document"
done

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
tar -C "$out" -czf "$archive" "$package"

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
