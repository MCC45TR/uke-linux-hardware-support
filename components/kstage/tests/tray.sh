#!/bin/bash
# SPDX-License-Identifier: MIT
# Exercise the real Plasma watcher and KWin effect on a private session bus.
set -euo pipefail
src=$(cd "$(dirname "$0")/.." && pwd)
tmp=$(mktemp -d)
trap 'sleep 0.6; rm -rf --one-file-system -- "$tmp"' EXIT
export XDG_CONFIG_HOME=$tmp/config XDG_DATA_HOME=$tmp/data XDG_RUNTIME_DIR=$tmp/run XDG_CACHE_HOME=$tmp/cache
export QT_FORCE_STDERR_LOGGING=1 WAYLAND_DISPLAY=kstage-tray-test
unset DISPLAY WAYLAND_SOCKET QT_QPA_PLATFORM QT_IM_MODULE
dir=$XDG_DATA_HOME/kwin/effects/ukestage
mkdir -m700 -p "$XDG_CONFIG_HOME" "$dir" "$XDG_RUNTIME_DIR" "$XDG_CACHE_HOME"
cp -r "$src/stage/." "$dir"
sed -i '/^    id: root$/a\    Timer { interval: 100; repeat: true; running: true; onTriggered: console.warn("TRAY-WINDOWS", root.running, root.clients.filter(w => w.minimized).length) }' "$dir/contents/ui/Stage.qml"
printf '[Plugins]\nukestageEnabled=false\nukestageflowEnabled=false\n' >"$XDG_CONFIG_HOME/kwinrc"
printf '[Stage]\nSingle=true\n' >"$XDG_CONFIG_HOME/ukestagerc"
awk '!/standard_session_servicedirs/' /usr/share/dbus-1/session.conf >"$tmp/bus.conf"
timeout 20 dbus-run-session --config-file="$tmp/bus.conf" -- bash -eu -s -- "$tmp" <<'SESSION'
ulimit -c 0
log=$1/kwin.log
QT_QPA_PLATFORM=offscreen kded6 >"$1/kded.log" 2>&1 &
kded=$!
kwin_wayland --virtual --width 1280 --height 800 --no-kactivities --no-lockscreen \
    --socket "$WAYLAND_DISPLAY" >"$log" 2>&1 &
kwin=$!
trap 'kill "$kwin" "$kded" 2>/dev/null || :; wait "$kwin" "$kded" 2>/dev/null || :' EXIT
sni=org.kde.StatusNotifierItem
watcher=org.kde.StatusNotifierWatcher
tray_item() {
    local entry service object title items
    items=$(busctl --user --json=short get-property "$watcher" /StatusNotifierWatcher "$watcher" RegisteredStatusNotifierItems)
    while IFS= read -r entry; do
        service=${entry%%/*}
        object=/${entry#*/}
        title=$(busctl --user get-property "$service" "$object" "$sni" Title 2>/dev/null) || continue
        if [[ $title == 's "KStage"' ]]; then
            echo "$service $object"
            return
        fi
    done < <(jq -r '.data[]' <<<"$items")
}
effects() { qdbus-qt6 org.kde.KWin /Effects "$@"; }
await_state() {
    for attempt in {1..50}; do
        if "$@"; then return; fi
        sleep .1
    done
    tail -35 "$log"
    return 1
}
ready() {
    effects isEffectLoaded ukestage 2>/dev/null | grep -qx false &&
        busctl --user get-property "$watcher" /StatusNotifierWatcher "$watcher" ProtocolVersion >/dev/null 2>&1
}
await_state ready
[[ -z $(tray_item) ]]
echo 'TRAY-PASS absent-when-disabled'
effects loadEffect ukestage | grep -qx true
has_tray() { [[ -n $(tray_item) ]]; }
await_state has_tray
read -r service object <<<"$(tray_item)"
menu=$(busctl --user --json=short get-property "$service" "$object" "$sni" Menu | jq -r .data)
layout() { busctl --user --json=short call "$service" "$menu" com.canonical.dbusmenu GetLayout iias 0 1 0; }
toggle_id=$(layout | jq -er '.data[1][2][] | .data | select(.[1]["toggle-type"].data == "checkmark") | .[0]')
checked() {
    local expected=$1
    layout | jq -e --argjson id "$toggle_id" --argjson want "$expected" \
        '.data[1][2][] | .data | select(.[0] == $id) | .[1]["toggle-state"].data == $want' | grep -qx true
}
await_state checked 1
echo 'TRAY-PASS registered-with-grouping-on'
busctl --user get-property org.kde.KWin /KStage org.uke.KStage1 LoadedVersion | grep -Eq '^s "[0-9]+\.[0-9]+\.[0-9]+"$'
echo 'TRAY-PASS loaded-version-exposed'
for name in first second; do
    konsole --separate --builtin-profile --desktopfile "kstage-tray-$name" -e /usr/bin/sleep 15 >"$1/$name.log" 2>&1 &
    sleep .3
done
window_state() { grep 'TRAY-WINDOWS' "$log" | tail -1 | grep -q "TRAY-WINDOWS $*\$"; }
await_state window_state true 1
busctl --user call "$service" "$menu" com.canonical.dbusmenu Event isvu "$toggle_id" clicked i 0 0
await_state checked 0
await_state window_state false 0
effects isEffectLoaded ukestage | grep -qx true
[[ $(tray_item) == "$service $object" ]]
echo 'TRAY-PASS menu-pauses-with-effect-loaded'
busctl --user call "$service" "$object" "$sni" Activate ii 0 0
await_state checked 1
await_state window_state true 1
echo 'TRAY-PASS icon-resumes-grouping'
effects unloadEffect ukestage
no_tray() { [[ -z $(tray_item) ]]; }
await_state no_tray
! busctl --user get-property org.kde.KWin /KStage org.uke.KStage1 LoadedVersion >/dev/null 2>&1
echo 'TRAY-PASS removed-on-effect-unload'
SESSION
