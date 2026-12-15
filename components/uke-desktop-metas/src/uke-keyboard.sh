#!/bin/sh
# SPDX-License-Identifier: MIT
# KConfig runs this once as the user. Leave working providers and explicit
# disabling alone, including users who still have the earlier Uke provider.
set -eu
config=${XDG_CONFIG_HOME:-"$HOME/.config"}/kwinrc
[ -f "$config" ] && [ ! -L "$config" ] || exit 0
old=/usr/share/applications/org.uke.plasma.keyboard.desktop
new=/usr/share/applications/org.uke.PlasmaKeyboardRust.desktop
[ ! -e "$old" ] && [ -f "$new" ] && [ -x /usr/bin/uke-plasma-keyboard-rs ] || exit 0
case $(kreadconfig6 --file "$config" --group Wayland --key InputMethod) in
    "$old"|"${old##*/}")
        kwriteconfig6 --file "$config" --group Wayland --key InputMethod "$new" ;;
esac
