#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail
system="${1:?buildroot}/usr/lib/systemd/system"
user="$1/usr/lib/systemd/user"
for provider in packagekit-offline-update:pk dnf5-offline-transaction:dnf; do
    dir="$system/${provider%:*}.service.d"
    grep -q "^ExecStartPre=-.* plymouth-event begin-${provider#*:}$" "$dir"/65-uke-splash-*.conf
    grep -q "^ExecStopPost=-.* plymouth-event end-${provider#*:}$" "$dir"/65-uke-splash-*.conf
done
if grep -Eh '^Exec(Start|Stop)=' "$system"/*.service.d/65-uke-splash-*.conf; then exit 1; fi
test -f "$system/gdm.service.wants/uke-splash-gdm.service"
test -f "$system/system-update-pre.target.wants/uke-splash-events.path"
test -f "$user/graphical-session.target.wants/uke-splash-notify.service"
test "$(stat -c %a "$1/var/lib/uke-splash")" = 755
