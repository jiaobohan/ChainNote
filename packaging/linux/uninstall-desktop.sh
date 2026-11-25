#!/usr/bin/env bash
# Removes the user-level desktop entry and hicolor icons installed by
# `install-desktop.sh`. The portable folder, settings, session and recovery
# snapshots are not touched.
#
#   ./uninstall-desktop.sh
#
# This is the standalone uninstall entry point; it delegates to
# `install-desktop.sh --uninstall` so the removal logic lives in one place.
# Delete the extracted folder afterwards to remove the program itself.

set -euo pipefail

package_dir=$(dirname -- "$(readlink -f -- "$0")")
installer="$package_dir/install-desktop.sh"
if [ ! -x "$installer" ]; then
    echo "missing $installer; run this from the extracted ChainNote package" >&2
    exit 1
fi

"$installer" --uninstall

echo ""
echo "The program folder and user data are unchanged:"
echo "  folder: $package_dir"
echo "  data  : ${XDG_CONFIG_HOME:-$HOME/.config}/chainnote"
echo "          ${XDG_DATA_HOME:-$HOME/.local/share}/chainnote"
echo "Delete the folder to finish uninstalling; remove the data directories only"
echo "if you also want to drop settings, sessions and recovery snapshots."
