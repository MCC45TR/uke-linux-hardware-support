#!/usr/bin/env bash
set -euo pipefail

if [[ ${1:-} != --isolated ]]; then
    probe=$(realpath -- "${1:?Provide kwin_static_window_probe}")
    fixture=$(realpath -- "${2:?Provide kwin_input_fixture}")
    test_plugins=$(realpath -- "${3:?Provide the test Qt plugin directory}")
    production_plugins=$(realpath -- "${4:?Provide the production Qt plugin directory}")
    for scenario in full refused cancelled; do
        plugins=$test_plugins
        if [[ $scenario == refused ]]; then plugins=$production_plugins; fi
        timeout 35s dbus-run-session -- bash "$0" --isolated "$probe" "$fixture" "$scenario" "$plugins"
    done
    exit 0
fi

probe=$2 fixture=$3 scenario=$4 plugins=$5
scratch=$(mktemp -d /var/tmp/uke-windows.XXXXXXXX)
printf 'Private window fixture evidence %s\n' "$scratch"
umask 077
install -d -m 700 "$scratch"/{config,data,cache,runtime}
touch "$scratch/runtime/"{.uke-static-windows-fixture,.uke-static-pointer-fixture}
ln -s -- "$probe" "$scratch/runtime/uke-static-test-provider"
printf '[Wayland]\nInputMethod=/usr/share/applications/org.uke.PlasmaKeyboardRust.desktop\n' >"$scratch/config/kwinrc"
export XDG_CONFIG_HOME="$scratch/config" XDG_DATA_HOME="$scratch/data" XDG_CACHE_HOME="$scratch/cache"
export XDG_RUNTIME_DIR="$scratch/runtime" WAYLAND_DISPLAY=uke-setup-proof
export DBUS_SYSTEM_BUS_ADDRESS="${DBUS_SESSION_BUS_ADDRESS:?Start a private D-Bus session}"
export QT_QPA_PLATFORM=wayland QT_QUICK_BACKEND=software LIBGL_ALWAYS_SOFTWARE=1
export QT_NO_XDG_DESKTOP_PORTAL=1 QT_FORCE_STDERR_LOGGING=1 UKE_STATIC_WINDOWS_PROBE=1 UKE_KWIN_ISOLATED_INPUT=1
export UKE_STATIC_POINTER_TEST=1 UKE_STATIC_DESKTOP_SCENARIO="$scenario" QT_PLUGIN_PATH="$plugins"
unset WAYLAND_SOCKET DISPLAY QT_IM_MODULE QT_IM_MODULES
ulimit -c 0

cat >"$scratch/config/kwinrulesrc" <<'RULES'
[General]
count=4
rules=1,2,3,4

[1]
title=UkeStaticPinned
titlematch=1
screen=0
screenrule=2
position=100,100
positionrule=3

[2]
title=UkeStaticMovable
titlematch=1
position=400,100
positionrule=3

[3]
title=UkeStaticLate
titlematch=1
position=200,260
positionrule=3

[4]
title=UkeStaticBetween
titlematch=1
position=100,380
positionrule=3
RULES

cat >"$scratch/Window.qml" <<'QML'
import QtQuick
import QtQuick.Window

Window {
    id: fixtureWindow
    width: 260
    height: 180
    title: Qt.application.arguments[Qt.application.arguments.length - 1]
    visible: true
    Component.onCompleted: console.warn("FIXTURE_CREATED", title)
    onScreenChanged: console.warn("FIXTURE_SCREEN", title, screen.name)
    onActiveChanged: console.warn("FIXTURE_ACTIVE", title, active)
    MouseArea {
        anchors.fill: parent
        enabled: fixtureWindow.title === "UkeStaticLate"
        onPressed: console.warn("FIXTURE_MANUAL_MOVE", fixtureWindow.startSystemMove())
    }
}
QML

pids=()
cleanup() {
    local pid
    for pid in "${pids[@]}"; do kill "$pid" 2>/dev/null || true; done
    wait 2>/dev/null || true
}
trap cleanup EXIT
wait_for() {
    local pattern=$1 log=$2
    for _ in {1..90}; do
        if grep -Fqs "$pattern" "$log"; then return; fi
        sleep .05
    done
    printf 'Missing %s in %s\n' "$pattern" "$log" >&2
    tail -n 20 "$log" >&2
    return 1
}
launch() {
    local title=$1
    /usr/lib64/qt6/bin/qml "$scratch/Window.qml" -- "$title" >"$scratch/$title.log" 2>&1 &
    pids+=("$!")
    wait_for "FIXTURE_CREATED $title" "$scratch/$title.log"
}
kwin_log=$scratch/kwin.log
WAYLAND_DEBUG=server kwin_wayland --virtual --width 800 --height 600 --output-count 2 --socket "$WAYLAND_DISPLAY" \
    --no-lockscreen --no-global-shortcuts --no-kactivities --inputmethod "$XDG_RUNTIME_DIR/uke-static-test-provider" >"$kwin_log" 2>&1 &
pids+=("$!")
wait_for UKE_WINDOWS_READY "$kwin_log"
timeout 5s kscreen-doctor output.Virtual-0.position.0,0 output.Virtual-1.position.800,0 \
    output.Virtual-0.priority.1 output.Virtual-1.priority.2
if [[ $scenario != full ]]; then
    timeout 5s kscreen-doctor output.Virtual-1.mirror.Virtual-0
fi
snapshot() { timeout 5s kscreen-doctor -j | jq -S '.outputs | sort_by(.name)'; }
snapshot >"$scratch/before.json"
loaded=(busctl --user --timeout=3 get-property org.kde.KWin /Plugins org.kde.KWin.Plugins LoadedPlugins)

launch UkeStaticPinned
launch UkeStaticMovable
movable=$scratch/UkeStaticMovable.log
late=$scratch/UkeStaticLate.log
between=$scratch/UkeStaticBetween.log
timeout 3s "$fixture" mouse 440 150
wait_for 'FIXTURE_ACTIVE UkeStaticMovable true' "$movable"
before_start=$(wc -l <"$kwin_log")
touch "$XDG_RUNTIME_DIR/start-1"
if [[ $scenario != full ]]; then
    wait_for "UKE_WINDOWS_ROLLBACK $scenario" "$kwin_log"
    snapshot >"$scratch/after.json"
    cmp -- "$scratch/before.json" "$scratch/after.json"
    changes=$(sed -n "$((before_start + 1)),\$p" "$kwin_log" | grep -Ec 'kde_output_configuration_v2#[0-9]+\.applied\(')
    [[ $changes == 2 ]]
    if sed -n "$((before_start + 1)),\$p" "$kwin_log" | grep -F 'send_to_output(' >/dev/null; then exit 1; fi
    touch "$XDG_RUNTIME_DIR/done"
    wait_for UKE_WINDOWS_COMPLETE "$kwin_log"
    printf '%s after display submission restored the complete original layout.\n' "$scenario"
    exit 0
fi
wait_for 'FIXTURE_SCREEN UkeStaticMovable Virtual-1' "$movable"
snapshot >"$scratch/active.json"
cmp -- "$scratch/before.json" "$scratch/active.json"
[[ $(busctl --user --timeout=3 call org.kde.KWin /KWin org.kde.KWin activeOutputName) == 's "Virtual-1"' ]]
[[ $("${loaded[@]}") == *'"uke_static_pointer"'* ]]
if grep -Fq 'FIXTURE_ACTIVE UkeStaticMovable false' "$movable"; then exit 1; fi

launch UkeStaticLate
wait_for 'FIXTURE_SCREEN UkeStaticLate Virtual-1' "$late"
before_drag=$(wc -l <"$kwin_log")
timeout 3s "$fixture" drag 1055 315 1170 365
wait_for 'FIXTURE_MANUAL_MOVE true' "$late"
sed -n "$((before_drag + 1)),\$p" "$kwin_log" | grep -E '\.geometry\(1[01][0-9]{2}, (2[89][0-9]|3[0-9]{2}), 260, 208\)' >/dev/null
late_tablet_visits=$(grep -Fc 'FIXTURE_SCREEN UkeStaticLate Virtual-0' "$late" || true)
touch "$XDG_RUNTIME_DIR/stop-1"
wait_for 'UKE_WINDOWS_RESTORING 1' "$kwin_log"
wait_for 'FIXTURE_SCREEN UkeStaticMovable Virtual-0' "$movable"
snapshot >"$scratch/after-1.json"
cmp -- "$scratch/before.json" "$scratch/after-1.json"
[[ $("${loaded[@]}") != *'"uke_static_pointer"'* ]]

launch UkeStaticBetween
touch "$XDG_RUNTIME_DIR/start-2"
wait_for 'FIXTURE_SCREEN UkeStaticBetween Virtual-1' "$between"
touch "$XDG_RUNTIME_DIR/stop-2"
wait_for 'UKE_WINDOWS_RESTORING 2' "$kwin_log"
wait_for 'FIXTURE_SCREEN UkeStaticBetween Virtual-0' "$between"
snapshot >"$scratch/after-2.json"
cmp -- "$scratch/before.json" "$scratch/after-2.json"
[[ $("${loaded[@]}") != *'"uke_static_pointer"'* ]]
[[ $(grep -Fc 'FIXTURE_SCREEN UkeStaticLate Virtual-0' "$late" || true) == "$late_tablet_visits" ]]
if grep -Fq 'FIXTURE_SCREEN UkeStaticPinned Virtual-1' "$scratch/UkeStaticPinned.log"; then exit 1; fi
touch "$XDG_RUNTIME_DIR/done"
wait_for UKE_WINDOWS_COMPLETE "$kwin_log"
printf 'Existing and newly mapped windows moved and restored. Focus, the forced output rule and the later manual move were preserved.\n'
