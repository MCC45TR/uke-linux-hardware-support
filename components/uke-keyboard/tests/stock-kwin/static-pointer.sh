#!/usr/bin/env bash
set -euo pipefail
if [[ ${1:-} != --isolated ]]; then
    fixture=$(realpath -- "${1:?Provide kwin_input_fixture}")
    provider=$(realpath -- "${2:?Provide kwin_static_pointer_probe}")
    test_plugins=$(realpath -- "${3:?Provide the test Qt plugin directory}")
    production_plugins=$(realpath -- "${4:?Provide the production Qt plugin directory}")
    script=$(realpath -- "${BASH_SOURCE[0]}")
    for mode in production owner lock; do
        plugins=$test_plugins
        if [[ $mode == production ]]; then plugins=$production_plugins; fi
        timeout 35s dbus-run-session -- bash "$script" --isolated "$mode" "$plugins" "$fixture" "$provider"
    done
    exit 0
fi

mode=$2 plugins_dir=$3 fixture=$4 provider=$5
session=$(mktemp -d /var/tmp/uke-boundary.XXXXXXXX)
printf 'Private boundary evidence %s\n' "$session"
umask 077
mkdir -p "$session"/{runtime,config,data,cache,state}
export DBUS_SYSTEM_BUS_ADDRESS="${DBUS_SESSION_BUS_ADDRESS:?Start a private D-Bus session}"
export XDG_RUNTIME_DIR="$session/runtime" XDG_CONFIG_HOME="$session/config"
export XDG_DATA_HOME="$session/data" XDG_CACHE_HOME="$session/cache" XDG_STATE_HOME="$session/state"
export XDG_CURRENT_DESKTOP=KDE XDG_SESSION_TYPE=wayland KDE_SESSION_VERSION=6
export QT_QPA_PLATFORM=wayland WAYLAND_DISPLAY=uke-setup-proof QT_QUICK_BACKEND=software
export QT_NO_XDG_DESKTOP_PORTAL=1 QT_FORCE_STDERR_LOGGING=1 LIBGL_ALWAYS_SOFTWARE=1
export UKE_KWIN_ISOLATED_INPUT=1 UKE_STATIC_POINTER_TEST=1
unset WAYLAND_SOCKET DISPLAY QT_IM_MODULE QT_IM_MODULES
ln -s -- "$provider" "$XDG_RUNTIME_DIR/uke-static-test-provider"
touch "$XDG_RUNTIME_DIR/.uke-static-pointer-fixture"
printf '[Wayland]\nInputMethod=/usr/share/applications/org.uke.PlasmaKeyboardRust.desktop\n' > "$XDG_CONFIG_HOME/kwinrc"
export QT_PLUGIN_PATH="$plugins_dir"
ulimit -c 0
cat >"$session/config/kwinrulesrc" <<'RULES'
[General]
count=2
rules=1,2

[1]
Description=Place the tablet fixture
title=Virtual-0
titlematch=1
position=0,0
positionrule=3

[2]
Description=Place the external fixture
title=Virtual-1
titlematch=1
position=800,0
positionrule=3
RULES
cat >"$session/Window.qml" <<'QML'
import QtQuick
import QtQuick.Window
Window {
    id: fixtureWindow
    property string outputName: Qt.application.arguments[Qt.application.arguments.length - 1]
    title: outputName
    flags: Qt.Window | Qt.FramelessWindowHint
    width: 800
    height: 600
    visible: true
    Component.onCompleted: console.warn("FIXTURE_OPEN", outputName, screen.name)
    onScreenChanged: console.warn("FIXTURE_SCREEN", outputName, screen.name)
    onActiveChanged: console.warn("FIXTURE_FOCUS", outputName, active)
    MouseArea {
        anchors.fill: parent
        onPressed: function(mouse) {
            console.warn("FIXTURE_PRESS", fixtureWindow.outputName, mouse.x, mouse.y)
        }
        onReleased: function(mouse) {
            console.warn("FIXTURE_RELEASE", fixtureWindow.outputName, mouse.x, mouse.y)
        }
        onClicked: console.warn("FIXTURE_CLICK", fixtureWindow.outputName)
        onPositionChanged: function(mouse) {
            if (pressed)
                console.warn("FIXTURE_DRAG", fixtureWindow.outputName, mouse.x, mouse.y)
        }
    }
}
QML
kwin= tablet= external=
cleanup() {
    local pid
    for pid in "$external" "$tablet" "$kwin"; do
        if [[ -n $pid ]]; then kill "$pid" 2>/dev/null || true; fi
    done
    wait 2>/dev/null || true
}
trap cleanup EXIT
kwin_wayland --virtual --width 800 --height 600 --output-count 2 --socket "$WAYLAND_DISPLAY" \
    --inputmethod "$XDG_RUNTIME_DIR/uke-static-test-provider" --no-global-shortcuts --no-kactivities >"$session/kwin.log" 2>&1 &
kwin=$!
wait_for() {
    local needle=$1 pathname=$2
    for _ in {1..65}; do
        if grep -Fq "$needle" "$pathname"; then return 0; fi
        kill -0 "$kwin"
        sleep .06
    done
    tail -n 20 "$pathname" >&2
    return 1
}
for _ in {1..60}; do
    [[ -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ]] && break
    kill -0 "$kwin"
    sleep .05
done
test -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY"
timeout 5s kscreen-doctor output.Virtual-0.position.0,0 output.Virtual-1.position.800,0
WAYLAND_DEBUG=client /usr/lib64/qt6/bin/qml "$session/Window.qml" -- Virtual-0 >"$session/tablet.log" 2>&1 &
tablet=$!
wait_for 'FIXTURE_OPEN Virtual-0 Virtual-0' "$session/tablet.log"
WAYLAND_DEBUG=client /usr/lib64/qt6/bin/qml "$session/Window.qml" -- Virtual-1 >"$session/external.log" 2>&1 &
external=$!
wait_for 'FIXTURE_OPEN Virtual-1' "$session/external.log"
sleep .2
timeout 3s "$fixture" mouse 900 170
wait_for 'FIXTURE_CLICK Virtual-1' "$session/external.log"
plugins=(busctl --user --timeout=3 call org.kde.KWin /Plugins org.kde.KWin.Plugins)
loaded=(busctl --user --timeout=3 get-property org.kde.KWin /Plugins org.kde.KWin.Plugins LoadedPlugins)
control=(busctl --user --timeout=3 call org.kde.KWin /org/uke/PlasmaKeyboardRust/StaticPointer1 org.uke.PlasmaKeyboardRust.StaticPointer1)
screen=(busctl --user --timeout=3 call org.freedesktop.ScreenSaver /ScreenSaver org.freedesktop.ScreenSaver)
command_probe() { printf '%s\n' "$*" | timeout 4s socat - "UNIX-CONNECT:$XDG_RUNTIME_DIR/static-pointer-probe"; }
check_probe() {
    local expected=$1 answer
    shift
    answer=$(command_probe "$@")
    printf 'Provider %s returned %s\n' "$*" "$answer"
    [[ $answer == "$expected" ]]
}
wait_unload() {
    local current
    for _ in {1..70}; do
        current=$("${loaded[@]}") || return 1
        if [[ $current != *'"uke_static_pointer"'* ]]; then return 0; fi
        sleep .06
    done
    return 1
}
for _ in {1..65}; do
    [[ -S $XDG_RUNTIME_DIR/static-pointer-probe ]] && break
    kill -0 "$kwin"
    sleep .06
done
[[ -S $XDG_RUNTIME_DIR/static-pointer-probe ]]
initial=$("${loaded[@]}")
[[ $initial != *'"uke_static_pointer"'* ]]
[[ $("${plugins[@]}" LoadPlugin s uke_static_pointer) == 'b true' ]]
[[ $("${control[@]}" Acquire ss Virtual-0 Virtual-1) == 'b false' ]]
printf 'Ordinary session caller was denied.\n'
if [[ $mode == production ]]; then
    check_probe 'declined KWin declined the static pointer boundary' acquire Virtual-0 Virtual-1
    wait_unload
    printf 'The production binary rejected the synthetic provider and unloaded while idle.\n'
    exit 0
fi
check_probe 'declined KWin declined the static pointer boundary' acquire Virtual-1 Virtual-0
check_probe acquired acquire Virtual-0 Virtual-1
[[ $("${control[@]}" Release) == 'b false' ]]
check_probe active receive
timeout 3s "$fixture" drag 900 170 710 200
wait_for "FIXTURE_DRAG Virtual-1" "$session/external.log"
! grep -Fq "FIXTURE_FOCUS Virtual-1 false" "$session/external.log"
pressed='wl_pointer#[0-9]+\.button\(.*272, 1\)'
released='wl_pointer#[0-9]+\.button\(.*272, 0\)'
before_press=$(grep -Ec "$pressed" "$session/external.log" || true)
before_release=$(grep -Ec "$released" "$session/external.log" || true)
timeout 4s "$fixture" stress 900 170 755 150
for _ in {1..35}; do
    after_press=$(grep -Ec "$pressed" "$session/external.log" || true)
    after_release=$(grep -Ec "$released" "$session/external.log" || true)
    if (( after_press >= before_press+64 && after_release >= before_release+64 )); then break; fi
    sleep .06
done
(( after_press == before_press+64 && after_release == before_release+64 ))
! grep -Eq "$pressed" "$session/tablet.log"
printf 'External client received all 64 press/release pairs and drag with focus.\n'
check_probe released release
wait_unload
timeout 3s "$fixture" burst 900 170 755 150
wait_for 'FIXTURE_CLICK Virtual-0' "$session/tablet.log"
printf 'Normal pointer behavior returned after Release.\n'
check_probe acquired acquire Virtual-0 Virtual-1
if [[ $mode == lock ]]; then
    "${screen[@]}" Lock
    for _ in {1..40}; do
        if [[ $("${screen[@]}" GetActive) == 'b true' ]]; then break; fi
        sleep .06
    done
    [[ $("${screen[@]}" GetActive) == 'b true' ]]
    check_probe revoked receive
    wait_unload
    check_probe 'declined KWin declined the static pointer boundary' acquire Virtual-0 Virtual-1
    wait_unload
    printf 'KScreenLocker revoked the boundary and denied reacquisition while locked.\n'
else
    timeout 5s kscreen-doctor output.Virtual-1.disable
    check_probe revoked receive
    wait_unload
    timeout 5s kscreen-doctor output.Virtual-1.enable output.Virtual-1.position.800,0
    check_probe acquired acquire Virtual-0 Virtual-1
    command_probe exit
    wait_unload
    printf 'Output removal and provider bus disconnect each revoked and unloaded the boundary.\n'
fi
kill -0 "$kwin"
