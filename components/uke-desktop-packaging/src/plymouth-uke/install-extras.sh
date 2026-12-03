#!/usr/bin/bash
# SPDX-License-Identifier: GPL-2.0-or-later
set -euo pipefail
export LC_ALL=C

if [[ $# -ne 3 ]]; then
    printf 'Usage: %s BUILDROOT UNIT_DIRECTORY LOCALE_DIRECTORY\n' "$0" >&2
    exit 64
fi
source=$(dirname -- "$0")
units=$1$2
for catalog in "$source"/po/*.po; do
    lang=${catalog##*/}
    destination=$1$3/${lang%.po}/LC_MESSAGES/uke-plymouth.mo
    install -d "$(dirname -- "$destination")"
    msgfmt --check --output-file="$destination" "$catalog"
done
install -Dm644 "$source/systemd/50-uke-boot-failure.conf" "$units/service.d/50-uke-boot-failure.conf"
install -Dm644 "$source/systemd/uke-plymouth-failure@.service" "$units/uke-plymouth-failure@.service"
install -Dm644 "$source/systemd/99-uke-failure-no-recursion.conf" \
    "$units/uke-plymouth-failure@.service.d/99-uke-failure-no-recursion.conf"
