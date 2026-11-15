#!/usr/bin/env bash
# Builds the Linux x64 portable package:
#
#   dist/ChainNote-<version>-linux-x86_64/            unpacked portable folder
#   dist/ChainNote-<version>-linux-x86_64.tar.gz      redistributable archive
#   dist/ChainNote-<version>-x86_64.AppImage          when appimagetool is available
#   dist/SHA256SUMS.txt                              checksums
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
    mkdir -p "$appdir/usr/bin" "$appdir/usr/share/applications"         "$appdir/usr/share/icons/hicolor/256x256/apps" "$appdir/usr/share/icons/hicolor/scalable/apps"
    install -m 0755 "$binary" "$appdir/usr/bin/chainnote"
    install -m 0644 packaging/linux/chainnote.desktop "$appdir/chainnote.desktop"
    install -m 0644 packaging/linux/chainnote.desktop "$appdir/usr/share/applications/chainnote.desktop"
    install -m 0644 ui/icon.png "$appdir/chainnote.png"
    install -m 0644 ui/icon.png "$appdir/usr/share/icons/hicolor/256x256/apps/chainnote.png"
    install -m 0644 ui/icon.svg "$appdir/usr/share/icons/hicolor/scalable/apps/chainnote.svg"
    ln -sf chainnote.png "$appdir/.DirIcon"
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
