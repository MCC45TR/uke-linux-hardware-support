#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail

installed=$(realpath -e -- "${1:?staged unit directory}")
stock=${2:-/usr/lib/systemd/system}
unit=$installed/uke-plymouth-offline.service
grep -Fx 'Wants=uke-plymouth-offline.service' "$installed/system-update.target.d/50-uke-plymouth.conf"
grep -Fx 'Wants=plymouth-start.service system-update-pre.target' "$unit"
grep -Fx 'After=plymouth-start.service' "$unit"
grep -Fx 'Before=system-update-pre.target shutdown.target' "$unit"
grep -Fx 'ConditionKernelCommandLine=!plymouth.enable=0' "$unit"
grep -Fx 'ConditionPathIsSymbolicLink=|/system-update' "$unit"
grep -Fx 'ConditionPathIsSymbolicLink=|/etc/system-update' "$unit"
mapfile -t commands < <(sed -n 's/^ExecStart=//p' "$unit")
[[ ${#commands[@]} == 2 ]]
[[ ${commands[0]} == '-/usr/bin/plymouth change-mode --updates' ]]
[[ ${commands[1]} == '-/usr/bin/plymouth show-splash' ]]
grep -Fx 'TimeoutStartSec=3s' "$unit"
grep -Fx 'RuntimeDirectory=uke-plymouth-offline' "$unit"
grep -Fx 'RemainAfterExit=yes' "$unit"
recover=$installed/uke-plymouth-offline-recover.service
grep -Fx 'OnFailure=uke-plymouth-offline-recover.service' \
    "$installed/plymouth-start.service.d/60-uke-offline-recover.conf"
grep -Fx 'ConditionPathIsDirectory=/run/uke-plymouth-offline' "$recover"
grep -Fx 'StartLimitIntervalSec=infinity' "$recover"
grep -Fx 'StartLimitBurst=1' "$recover"
grep -Fx 'ExecStart=/usr/bin/systemctl start plymouth-start.service' "$recover"
grep -Fx 'TimeoutStartSec=4s' "$recover"

# Use the installed Fedora unit when available. Mock uninstalled providers
# only at their transaction interface, with a harmless executable.
work=$(mktemp -d)
trap 'find "$work" -depth -delete' EXIT
mkdir "$work/system-update.target.wants"
install -d -m700 "$work/runtime"
install -m644 "$stock/system-update.target" "$work/"
cp -r -- "$installed/system-update.target.d" "$work/"
cp -r -- "$installed/plymouth-start.service.d" "$work/"
install -m644 "$unit" "$recover" "$work/"
for provider in dnf5-offline-transaction.service packagekit-offline-update.service; do
    if [[ -f $stock/$provider ]]; then
        grep -Eq '^After=.*\bsystem-update-pre[.]target\b' "$stock/$provider"
        sed 's@^ExecStart=.*@ExecStart=/usr/bin/true@' "$stock/$provider" >"$work/$provider"
    else
        cat >"$work/$provider" <<'UNIT'
[Unit]
DefaultDependencies=no
After=system-update-pre.target
Before=system-update.target
[Service]
Type=oneshot
ExecStart=/usr/bin/true
UNIT
    fi
    ln -s "../$provider" "$work/system-update.target.wants/$provider"
done

# The verifier uses the real systemd ordering logic. It never runs these units.
# Use a private user-manager directory so an unprivileged RPM builder can
# verify the same explicit ordering graph.
if ! XDG_RUNTIME_DIR="$work/runtime" SYSTEMD_UNIT_PATH="$work:$stock" \
        systemd-analyze --user --man=no --generators=no \
        --recursive-errors=no verify "$work/system-update.target" >"$work/verify.log" 2>&1 ||
   grep -Ei 'ordering cycle|deleted (the )?job' "$work/verify.log"; then
    cat "$work/verify.log" >&2
    exit 1
fi
printf '%s\n' 'PASS: offline target starts Plymouth before DNF5 and PackageKit'
