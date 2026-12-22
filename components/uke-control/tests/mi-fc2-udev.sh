#!/usr/bin/bash
# SPDX-License-Identifier: GPL-2.0-only
# Run as an unprivileged user on Uke with a USB-C peer attached.
# udevadm test simulates rule evaluation without delivering any events.
set -euo pipefail

partner=/sys/class/typec/port0-partner
[[ $(realpath -e "$partner") == /sys/devices/platform/pmic-glink/pmic_glink.ucsi.0/typec/port0/port0-partner ]]
identity=$(stat -Lc '%d:%i' "$partner")
alias_path=/sys/subsystem/typec/devices/port0-partner
unit=$(systemd-escape --path --suffix=device "$alias_path")
legacy=true
[[ ! -e /sys/module/typec_ucsi/parameters/uke_mifc_dispatch ]] || legacy=false
systemctl cat uke-mi-fc2.service | grep -Fx "BindsTo=$unit"

for action in add change bind unbind; do
    udevadm test --action="$action" --json=short "$partner" |
        jq -e --arg alias "$alias_path" --arg action "$action" --argjson legacy "$legacy" '
        .properties |
        (index("SYSTEMD_ALIAS=" + $alias) != null) and
        any(.[]; startswith("CURRENT_TAGS=") and contains(":systemd:")) and
        ((index("SYSTEMD_WANTS=uke-mi-fc2.service") != null) == ($legacy and $action == "add"))
        ' >/dev/null || { echo "Unexpected MI FC2 properties on $action" >&2; exit 1; }
    echo "$action OK"
done
# A remove event can inherit the database properties of the old device.
# Check that the rule itself does not assign them on removal.
grep -F 'ENV{SYSTEMD_ALIAS}' /usr/lib/udev/rules.d/76-uke-mi-fc2.rules |
    grep -F 'ACTION!="remove"' >/dev/null
[[ $(stat -Lc '%d:%i' "$partner") == "$identity" ]]
