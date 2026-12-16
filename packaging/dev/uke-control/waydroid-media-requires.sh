#!/usr/bin/bash
# SPDX-License-Identifier: MIT
# Installed with the backend but used only by waydroid-container.service.
set -euo pipefail
export LC_ALL=C
if (($# == 1)); then
    helper=$1
else
    (($# == 0))
    IFS= read -r helper
fi
[[ -s $helper && ${helper##*/} == uke-waydroid-media-prepare ]]
requires=$(/usr/lib/rpm/elfdeps --requires "$helper" | sort -u)
for library in Qt6Core Qt6Xml ext2fs; do
    grep -qE "^lib${library}[.]so[.]" <<< "$requires"
done
while IFS= read -r dep; do
    case $dep in
        libQt6Core.so.*|libQt6Xml.so.*) printf '(%s if waydroid)\n' "$dep";;
        libQt*|libKF*|libgtk*|libadwaita*) echo "Unexpected media dependency: $dep" >&2; exit 1;;
        *) printf '%s\n' "$dep";;
    esac
done <<< "$requires"
