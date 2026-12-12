#!/usr/bin/bash
# SPDX-License-Identifier: MIT
# Read-only, run on the tablet before and after a measurement. No profile edits.
set -Eeuo pipefail
export LC_ALL=C
[[ $(uname -m) == aarch64 && $(getenforce) == Enforcing ]]
grep -zFxq xiaomi,uke /proc/device-tree/compatible
grep -zFxq qcom,sm7675 /proc/device-tree/compatible
[[ -z $(pgrep -x 'dnf|dnf5|rpm|fastboot' || :) && ! -e /run/systemd/shutdown/scheduled ]]
systemctl is-active --quiet uke-charge-protection.service
ukectl update status --json | jq -ce --arg release "$(uname -r)" '
    select(.complete and .running_kernel == $release and .current_slot == .next_boot_slot and
        (.pending_slot_switch|not) and .kernel_approval.running_kernel_approved and
        .kernel_approval.accepted_kernel_verified and .kernel_approval.accepted_slot == .current_slot and
        .kernel_approval.accepted_kernel == $release and .kernel_approval.candidate_kernel == null) |
    {running_kernel,current_slot,next_boot_slot}'
sha256sum /proc/sys/kernel/random/boot_id /usr/lib64/dri/v4l2_drv_video.so
rpm -q google-chrome-stable uke-core-meta libva kwin
rpm -qf /usr/lib64/dri/{v4l2,msm}_drv_video.so
battery=/sys/class/power_supply/qcom-battmgr-bat
if [[ -r "$battery/health" ]]; then
    printf 'Battery health %s\n' "$(<"$battery/health")"
    [[ $(<"$battery/health") == Good ]]
fi
if [[ -r "$battery/temp" ]]; then printf 'Battery temperature (0.1 C) %s\n' "$(<"$battery/temp")"; fi
seat=$(loginctl show-seat seat0 -p ActiveSession --value)
[[ -n "$seat" && $(loginctl show-session "$seat" -p Class --value) == user ]]
[[ $(loginctl show-session "$seat" -p LockedHint --value) == no ]]
user=$(loginctl show-session "$seat" -p Name --value)
runtime=/run/user/$(id -u "$user")
df -Pk / /boot /tmp "$runtime" | awk 'NR>1 {print "available KiB", $4}'
df -Pi / /boot /tmp "$runtime" | awk 'NR>1 {print "free inodes", $4}'
grep '^MemAvailable:' /proc/meminfo
session=(runuser -u "$user" -- env XDG_RUNTIME_DIR="$runtime" DBUS_SESSION_BUS_ADDRESS="unix:path=$runtime/bus")
display=$("${session[@]}" systemctl --user show-environment | sed -n 's/^WAYLAND_DISPLAY=//p')
[[ $display =~ ^wayland-[0-9]+$ && -S $runtime/$display ]]
"${session[@]}" WAYLAND_DISPLAY="$display" kscreen-doctor -j | jq -ce '
    [.outputs[] | select(.connected and .enabled) |
        {name,scale,hdr,wideColorGamut,mode:(.currentModeId as $id |
            [.modes[]|select(.id==$id)|{size,refreshRate}][0])}] | select(length>0)'
