#!/usr/bin/bash
# SPDX-License-Identifier: MIT
# Use an isolated root and exercise the installed function without a device.
set -euo pipefail
script=${1:-data/first-setup/first-setup-ready}
bash -n "$script"
root=$(mktemp -d)
trap 'rm -rf -- "$root"' EXIT
sed -n '/^slot_ready() {$/,/^}$/p' "$script" |
    sed 's|local path=/usr/libexec/senemos-uke/|local path=$root/|' >"$root/check"
source "$root/check"
for version in 7.4.0-16-senemos-development 7.3.9-72-senemos 7.4.0-15-unstable 7.3.6-35 7.4.11-senemos \
               7.4.0-016-senemos-development 7.4.0-16-unstable-senemos 7.4.0-16.fc46-senemos-development; do
    mkdir "$root/$version"
    for file in root-setup root-convert root-shutdown root-policy uke-hwkm-luks; do
        install -m755 /dev/null "$root/$version/$file"
    done
    case $version in
        *-016-*|*-unstable-senemos|*.fc46-*) if slot_ready "$version"; then exit 1; fi ;;
        *) slot_ready "$version" ;;
    esac
    rm "$root/$version/root-policy"
    if slot_ready "$version"; then exit 1; fi
    ln -s root-setup "$root/$version/root-policy"
    if slot_ready "$version"; then exit 1; fi
done
echo 'First setup kernel releases passed'
