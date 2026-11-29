#!/usr/bin/env bash
# Apply the unit changes to the assembled Control RPM payload.
set -Eeuo pipefail
[[ $# == 1 ]]
units=$1/usr/lib/systemd/system
source_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
{
    read -r swap_digest swap_name
    read -r clock_digest clock_name
} <"$source_dir/parent.sha256"
[[ $swap_name == 40-uke-swap-ready.conf && $clock_name == 75-uke-clock-floor.conf ]]
printf '%s  %s\n' "$swap_digest" "$units/uke-swap-ready.service.d/$swap_name" \
    "$clock_digest" "$units/chronyd.service.d/$clock_name" | sha256sum --check --strict
install -m644 "$source_dir/$swap_name" "$units/uke-swap-ready.service.d/$swap_name"
install -m644 "$source_dir/$clock_name" "$units/chronyd.service.d/$clock_name"
install -m644 "$source_dir/uke-clock-restore.service" "$units/uke-clock-restore.service"
mkdir -p "$units/sysinit.target.wants"
ln -s ../uke-clock-restore.service "$units/sysinit.target.wants/uke-clock-restore.service"
