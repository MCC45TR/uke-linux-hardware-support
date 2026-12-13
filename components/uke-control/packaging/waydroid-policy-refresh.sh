#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ ${1:-} == remove ]]; then
    [[ -x /usr/bin/semodule ]] || exit 0
    modules=$(semodule --list-modules=full)
    if awk '$1 == 400 && $2 == "uke_waydroid_binder" { found=1 } END { exit !found }' <<< "$modules"; then
        semodule -X 400 -r uke_waydroid_binder
    fi
    exit 0
fi

rpm -q --quiet waydroid || exit 0
rpm -q --quiet waydroid-selinux || exit 0
semodule -X 400 -i /usr/share/selinux/packages/uke_waydroid_binder.cil
systemd-tmpfiles --create /usr/lib/tmpfiles.d/uke-waydroid.conf
/usr/libexec/uke-waydroid-prepare
if [[ -d /run/systemd/system ]]; then
    systemctl daemon-reload
fi
