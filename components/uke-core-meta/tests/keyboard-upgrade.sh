#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export HOME="$work" XDG_CONFIG_HOME="$work/config" XDG_DATA_HOME="$work/data"
mkdir -p "$XDG_CONFIG_HOME" "$XDG_DATA_HOME/kconf_update" "$work/usr/bin" "$work/usr/share/applications"
cp "$1/uke-keyboard.upd" "$XDG_DATA_HOME/kconf_update/"
sed "s|/usr/|$work/usr/|g" "$1/uke-keyboard.sh" > "$XDG_DATA_HOME/kconf_update/uke-keyboard.sh"
old=$work/usr/share/applications/org.uke.plasma.keyboard.desktop
new=$work/usr/share/applications/org.uke.PlasmaKeyboardRust.desktop
touch "$new" "$work/usr/bin/uke-plasma-keyboard-rs"
chmod +x "$work/usr/bin/uke-plasma-keyboard-rs"
check() {
    printf '[Wayland]\nInputMethod=%s\nVirtualKeyboardMode=0\n[Other]\nKeep=true\n' "$1" > "$XDG_CONFIG_HOME/kwinrc"
    rm -f "$XDG_CONFIG_HOME/kconf_updaterc"
    /usr/libexec/kf6/kconf_update "$XDG_DATA_HOME/kconf_update/uke-keyboard.upd"
    [[ $(kreadconfig6 --file kwinrc --group Wayland --key InputMethod) == "$2" ]]
    grep -Fxq VirtualKeyboardMode=0 "$XDG_CONFIG_HOME/kwinrc"
    grep -Fxq Keep=true "$XDG_CONFIG_HOME/kwinrc"
}
check "$old" "$new"
check "${old##*/}" "$new"
check "" ""
check /usr/share/applications/org.kde.plasma.keyboard.desktop /usr/share/applications/org.kde.plasma.keyboard.desktop
check "$new" "$new"
touch "$old"
check "$old" "$old"
rm "$old" "$new"
check "$old" "$old"
