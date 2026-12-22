#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
base=$(realpath "${1:-$(dirname "$0")/../src}")
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
export XDG_CONFIG_DIRS=$work/site XDG_CONFIG_HOME=$work/home HOME=$work
mkdir -p "$XDG_CONFIG_DIRS" "$XDG_CONFIG_HOME"
cp "$base/kwinrc" "$XDG_CONFIG_DIRS/"
get() { kreadconfig6 --file kwinrc --group Input --key TabletMode --default auto; }
unset UKE_LOGIN_TABLET_MODE
# KWin treats any value other than on or off as automatic.
[[ $(get) != on && $(get) != off ]]
grep -qx 'Environment=UKE_LOGIN_TABLET_MODE=on' "$base/70-uke-login-tablet.conf"
! grep -q '^Exec' "$base/70-uke-login-tablet.conf" || exit 1
export UKE_LOGIN_TABLET_MODE=on
[[ $(get) == on ]]
for choice in auto off on; do
    printf '[Input]\nTabletMode=%s\n' "$choice" >"$XDG_CONFIG_HOME/kwinrc"
    [[ $(get) == "$choice" ]]
    [[ $(UKE_LOGIN_TABLET_MODE= get) == "$choice" ]]
done
[[ $(kreadconfig6 --file kwinrc --group Wayland --key InputMethod) == /usr/share/applications/org.uke.PlasmaKeyboardRust.desktop ]]
echo 'Plasma Login tablet mode, desktop fallback and explicit choices passed'
