#!/usr/bin/bash
# SPDX-License-Identifier: MIT
# Install observer hooks only. Never change a provider's command, failure
# policy or timeout and never allow a missing splash to block the provider.
set -euo pipefail
here=$(dirname "$0")
root=${1:?buildroot required}
system="$root/usr/lib/systemd/system"
user="$root/usr/lib/systemd/user"
install -d -m0755 "$root/var/lib/uke-splash"
hook() {
    local dir="$system/$1.service.d" kind=$2 action=$3
    install -d "$dir"
    printf '[Service]\n%s=-/usr/bin/timeout -k 0.1 0.7 /usr/bin/uke-control plymouth-event %s\n' \
        "$kind" "$action" >"$dir/65-uke-splash-$action.conf"
}
for provider in packagekit-offline-update:pk dnf5-offline-transaction:dnf; do
    hook "${provider%:*}" ExecStartPre "begin-${provider#*:}"
    hook "${provider%:*}" ExecStopPost "end-${provider#*:}"
done
for power in reboot poweroff halt kexec; do
    action=$power
    case $power in halt) action=poweroff;; kexec) action=cancel;; esac
    hook "plymouth-$power" ExecStartPre "$action"
done
for unit in systemd-fsck@ systemd-fsck-root systemd-firstboot; do
    action=fsck
    if [[ $unit == systemd-firstboot ]]; then action=setup; fi
    hook "$unit" ExecStartPre "$action"
    hook "$unit" ExecStartPost clear
done
# Preserve the existing emergency console command even if this observer fails.
for unit in emergency rescue; do
    install -d "$system/$unit.service.wants"
    ln -s ../uke-splash-maintenance.service "$system/$unit.service.wants/"
done
hook gdm ExecStartPre login
for unit in uke-splash-events.path uke-splash-events.service uke-splash-maintenance.service uke-splash-gdm.service uke-splash-wait.timer uke-splash-wait.service; do
    install -Dm644 "$here/$unit" "$system/$unit"
done
for target in sysinit.target system-update-pre.target; do
    install -d "$system/$target.wants"
    ln -s ../uke-splash-events.path "$system/$target.wants/"
done
install -d "$system/gdm.service.wants" "$system/plymouth-start.service.wants"
ln -s ../uke-splash-gdm.service "$system/gdm.service.wants/"
ln -s ../uke-splash-wait.timer "$system/plymouth-start.service.wants/"
install -Dm644 "$here/uke-splash-notify.service" "$user/uke-splash-notify.service"
install -d "$user/graphical-session.target.wants"
ln -s ../uke-splash-notify.service "$user/graphical-session.target.wants/"
install -d "$system/multi-user.target.wants"
for extension in service path; do
    unit=uke-splash-preparation.$extension
    install -Dm644 "$here/$unit" "$system/$unit"
    ln -s "../$unit" "$system/multi-user.target.wants/"
done
