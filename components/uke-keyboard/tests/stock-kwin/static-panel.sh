#!/usr/bin/env bash
set -euo pipefail

if [[ ${1:-} != --isolated ]]; then
    probe=$(realpath -- "${1:?Provide kwin_panel_probe}")
    fixture=$(realpath -- "${2:?Provide kwin_input_fixture}")
    exec timeout 30s dbus-run-session -- bash "$0" --isolated "$probe" "$fixture"
fi

probe=$2 fixture=$3
fixtures=$(cd -- "$(dirname -- "$0")" && pwd -P)
scratch=$(mktemp -d /var/tmp/uke-static-panel.XXXXXXXX)
printf 'Private panel fixture evidence %s\n' "$scratch"
umask 077
install -d -m 700 "$scratch"/{config,data,cache,runtime}
export XDG_CONFIG_HOME="$scratch/config" XDG_DATA_HOME="$scratch/data" XDG_CACHE_HOME="$scratch/cache"
export XDG_RUNTIME_DIR="$scratch/runtime" WAYLAND_DISPLAY=uke-setup-proof
export DBUS_SYSTEM_BUS_ADDRESS="${DBUS_SESSION_BUS_ADDRESS:?Start a private D-Bus session}"
export QT_QPA_PLATFORM=wayland QT_QUICK_BACKEND=software LIBGL_ALWAYS_SOFTWARE=1 QT_FORCE_STDERR_LOGGING=1
export QT_NO_XDG_DESKTOP_PORTAL=1 UKE_KWIN_ISOLATED_INPUT=1 UKE_TEST_VIRTUAL_KEYBOARD=1
export UKE_KWIN_PANEL_QML="$fixtures/StaticPanelProbe.qml"
unset DISPLAY WAYLAND_SOCKET QT_IM_MODULE QT_IM_MODULES XDG_SEAT
ulimit -c 0

cat >"$scratch/config/kwinrulesrc" <<'RULES'
[General]
count=1
rules=1

[1]
title=UkeStaticExternalTarget
titlematch=1
screen=1
screenrule=2
RULES
sed '/^Window {/a\    title: "UkeStaticExternalTarget"' "$fixtures/DesktopTarget.qml" >"$scratch/Target.qml"

kwin_log=$scratch/kwin.log
target_log=$scratch/target.log
target=
WAYLAND_DEBUG=server kwin_wayland --virtual --width 800 --height 600 --output-count 2 --socket "$WAYLAND_DISPLAY" \
    --no-lockscreen --no-global-shortcuts --no-kactivities --inputmethod "$probe" >"$kwin_log" 2>&1 &
kwin=$!
cleanup() {
    if [[ -n $target ]]; then kill "$target" 2>/dev/null || true; fi
    kill "$kwin" 2>/dev/null || true
    wait 2>/dev/null || true
}
trap cleanup EXIT
wait_for() {
    local pattern=$1 log=$2
    for _ in {1..100}; do
        if grep -Eqs "$pattern" "$log"; then return; fi
        sleep .05
    done
    printf 'Missing %s in %s\n' "$pattern" "$log" >&2
    tail -n 22 "$log" >&2
    return 1
}
for _ in {1..80}; do
    [[ -S $XDG_RUNTIME_DIR/$WAYLAND_DISPLAY ]] && break
    kill -0 "$kwin"
    sleep .05
done
[[ -S $XDG_RUNTIME_DIR/$WAYLAND_DISPLAY ]]
timeout 5s kscreen-doctor output.Virtual-0.position.0,0 output.Virtual-1.position.800,0
WAYLAND_DEBUG=client /usr/lib64/qt6/bin/qml "$scratch/Target.qml" >"$target_log" 2>&1 &
target=$!
wait_for 'UKE_STATIC_PANEL Virtual-0 800 600 ' "$kwin_log"
grep -E '\.get_layer_surface\(.*"uke-static-keyboard"\)' "$kwin_log"
read -r f5_x f5_y pad_x pad_y normal_x normal_y <<<"$(sed -n 's/^.*UKE_STATIC_PANEL Virtual-0 800 600 //p' "$kwin_log" | tail -1)"
wait_for 'wl_keyboard#[0-9]+\.enter\(' "$target_log"
timeout 3s "$fixture" mouse 950 130
timeout 3s "$fixture" touch "$f5_x" "$f5_y"
wait_for UKE_PC_F5 "$target_log"
sleep .2
motion_before=$(grep -Ec '\.pointer_motion\(' "$kwin_log" || true)
timeout 3s "$fixture" touch-drag "$pad_x" "$pad_y" "$((pad_x + 36))" "$pad_y"
for _ in {1..60}; do
    motion_after=$(grep -Ec '\.pointer_motion\(' "$kwin_log" || true)
    if (( motion_after > motion_before )); then break; fi
    sleep .1
done
(( motion_after > motion_before ))
timeout 3s "$fixture" touch "$normal_x" "$normal_y"
wait_for UKE_STATIC_PANEL_NORMAL "$kwin_log"
printf 'The tablet surface delivered F5 and pointer motion to the external session. Normal keyboard closed the surface.\n'
