#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Extend the combined spec only. Keep the verified recipe and adapter intact.
set -euo pipefail
top=$1
spec=$top/SPECS/uke-mesa.spec
[[ $(grep -c '^Source[0-9]' "$spec") == 6 ]]
install -m644 patches/combined/fd732-nv12.patch tests/fd732-nv12.sh "$top/SOURCES/"
sed -i '
    /^Source5: tp10-color.c$/a Source6: fd732-nv12.patch\nSource7: fd732-nv12.sh
    /^\/usr\/bin\/patch .* < %{SOURCE1}$/a /usr/bin/patch -p1 --batch --fuzz=0 < %{SOURCE6}
    /^"\$work\/uke-tp10-color"$/a bash %{SOURCE7} "$work"
' "$spec"
for line in 'Source6: fd732-nv12.patch' 'Source7: fd732-nv12.sh' \
    '/usr/bin/patch -p1 --batch --fuzz=0 < %{SOURCE6}' 'bash %{SOURCE7} "$work"'; do
    [[ $(grep -Fxc "$line" "$spec") == 1 ]]
done
