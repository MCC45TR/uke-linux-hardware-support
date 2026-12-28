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
    # Reject missing, fuzzy or empty status messages before installing an MO.
    msgcmp "$catalog" "$source/po/en_GB.po"
    destination=$1$3/${lang%.po}/LC_MESSAGES/uke-plymouth.mo
    install -d "$(dirname -- "$destination")"
    msgfmt --check --output-file="$destination" "$catalog"
done
install -Dm644 "$source/systemd/50-uke-boot-failure.conf" "$units/service.d/50-uke-boot-failure.conf"
install -Dm644 "$source/systemd/uke-plymouth-failure@.service" "$units/uke-plymouth-failure@.service"
install -Dm644 "$source/systemd/99-uke-failure-no-recursion.conf" \
    "$units/uke-plymouth-failure@.service.d/99-uke-failure-no-recursion.conf"
install -Dm644 "$source/systemd/uke-plymouth-offline.service" "$units/uke-plymouth-offline.service"
install -Dm644 "$source/systemd/50-uke-plymouth-offline.conf" "$units/system-update.target.d/50-uke-plymouth.conf"
install -Dm644 "$source/systemd/uke-plymouth-offline-recover.service" "$units/uke-plymouth-offline-recover.service"
install -Dm644 "$source/systemd/60-uke-offline-recover.conf" "$units/plymouth-start.service.d/60-uke-offline-recover.conf"
install -Dm644 "$source/org.uke.splash.policy" "$1/usr/share/polkit-1/actions/org.uke.splash.policy"
