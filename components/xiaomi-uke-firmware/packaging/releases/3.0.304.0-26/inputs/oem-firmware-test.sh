#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
source "$1"
source "$2"
manifest=$3
inventory
[[ $(bash "$2" --version) == 1.0.0 ]]
! bash "$2" flash
! bash "$2" stage extra
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
store=$work
if (stage </dev/null) 2>/dev/null; then exit 1; fi
[[ ! -e $store/$release ]]
mkdir "$work/set"
rows=
for name in $names; do
    printf %s "$name" > "$work/set/$name.img"
    sum=$(sha256sum < "$work/set/$name.img")
    rows+="$name ${#name} ${sum%% *}"$'\n'
done
rows=${rows%$'\n'}
verify_set "$work/set"
reject() {
    if (verify_set "$work/set") 2>/dev/null; then exit 1; fi
}
touch "$work/set/boot.img"
reject
rm "$work/set/boot.img"
mv "$work/set/abl.img" "$work/abl"
reject
ln -s "$work/abl" "$work/set/abl.img"
reject
rm "$work/set/abl.img"
printf bad > "$work/set/abl.img"
reject
cp "$work/abl" "$work/set/abl.img"
verify_set "$work/set"
cp "$manifest" "$work/manifest"
manifest=$work/manifest
printf ' ' >> "$manifest"
if (inventory) 2>/dev/null; then exit 1; fi
echo 'Uke OEM firmware set checks passed'
