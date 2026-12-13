#!/bin/bash
# SPDX-License-Identifier: MIT
# Load the gear dialog with the same KCM factory and module path as KWin.
set -euo pipefail
build=$(realpath "$1")
cmake --build "$build" --target check-settings -j2
ctest --test-dir "$build" --output-on-failure -R '^effect-(settings|dialog)$'
