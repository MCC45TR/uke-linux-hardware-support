#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
scratch=$(mktemp -d)
trap 'find "$scratch" -depth -delete' EXIT
export XDG_CONFIG_HOME="$scratch/config" XDG_CACHE_HOME="$scratch/cache" XDG_DATA_HOME="$scratch/data"
export QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software QT_IM_MODULE=qtvirtualkeyboard
export QT_VIRTUALKEYBOARD_LAYOUT_PATH="$scratch/layouts"
bash ../../packaging/install-layouts.sh "$QT_VIRTUALKEYBOARD_LAYOUT_PATH"
export QML_IMPORT_PATH="$PWD/import:$PWD/../../qml/plasma-style" LC_ALL=tr_TR.UTF-8
# Bound each suite independently so the dock tests still run after the
# gesture cases have used most of their allotted time.
for suite in "$PWD"/tst_*.qml; do
    timeout 40 "$(qtpaths6 --query QT_INSTALL_BINS)/qmltestrunner" -input "$suite" -platform offscreen
done

# KWin hosts the search field in the compositor, outside the provider's
# Qt Virtual Keyboard process. Keep the two input contexts independent.
env -u QT_IM_MODULE timeout 15 "$(qtpaths6 --query QT_INSTALL_BINS)/qmltestrunner" \
    -input "$PWD/../stock-kwin/tst_grid_search.qml" -platform offscreen
