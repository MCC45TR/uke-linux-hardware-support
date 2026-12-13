#!/usr/bin/env bash
set -euo pipefail

project=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
layouts=${1:?Provide the destination layout directory}
fedora=/usr/share/plasma/keyboard/layouts
[[ -r $fedora/tr_TR/main.qml ]]

mkdir -p -- "$layouts/tr_TR@f"
for layout in "$fedora"/*; do
    if [[ -d $layout ]]; then
        ln -s -- "$layout" "$layouts/${layout##*/}"
    fi
done
install -pm0644 -- "$project/qml/layouts/tr_TR@f/main.qml" "$layouts/tr_TR@f/main.qml"
for fallback in "$fedora/tr_TR/"*.fallback; do
    ln -s -- "$fallback" "$layouts/tr_TR@f/${fallback##*/}"
done
