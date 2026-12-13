#!/usr/bin/env bash
set -euo pipefail

probe=$(realpath -- "$1")
pointer=$(realpath -- "$2")
fixture=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
scratch=$(mktemp -d)
trap 'find "$scratch" -depth -delete' EXIT
install -d -m 700 "$scratch"/{config,data,cache,runtime}
export XDG_CONFIG_HOME="$scratch/config" XDG_DATA_HOME="$scratch/data"
export XDG_CACHE_HOME="$scratch/cache" XDG_RUNTIME_DIR="$scratch/runtime"
export WAYLAND_DISPLAY=uke-setup-proof QT_QUICK_BACKEND=software QT_NO_XDG_DESKTOP_PORTAL=1
export QT_FORCE_STDERR_LOGGING=1
export UKE_KWIN_ISOLATED_INPUT=1 UKE_TEST_VIRTUAL_KEYBOARD=1
export UKE_KWIN_PANEL_QML="$fixture/BlurPanelProbe.qml"
unset DISPLAY WAYLAND_SOCKET XDG_SEAT QT_IM_MODULE
ulimit -c 0
printf '[Wayland]\nVirtualKeyboardMode=2\n[Windows]\nOverlayVirtualKeyboardOnWindows=false\n[Plugins]\nblurEnabled=true\n' >"$XDG_CONFIG_HOME/kwinrc"

dbus-run-session -- bash -s -- "$probe" "$pointer" "$fixture" "$scratch" <<'SESSION'
set -euo pipefail
probe=$1 pointer=$2 fixture=$3 scratch=$4
WAYLAND_DEBUG=server kwin_wayland --virtual --width 800 --height 640 --socket "$WAYLAND_DISPLAY" \
    --no-lockscreen --no-global-shortcuts --no-kactivities --inputmethod "$probe" \
    >"$scratch/kwin.log" 2>&1 &
kwin=$!
client=
cleanup() {
    if [[ -n $client ]]; then
        kill "$client" 2>/dev/null || true
        wait "$client" 2>/dev/null || true
    fi
    kill "$kwin" 2>/dev/null || true
    wait "$kwin" 2>/dev/null || true
}
trap cleanup EXIT

record() {
    for attempt in {1..60}; do
        if grep -qE "$2" "$1"; then return 0; fi
        sleep .1
    done
    printf 'Missing %s in %s\n' "$2" "$1" >&2
    tail -n 15 "$1" >&2
    return 1
}
for attempt in {1..60}; do
    [[ ! -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ]] || break
    kill -0 "$kwin"
    sleep .1
done
test -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY"
QT_QPA_PLATFORM=wayland /usr/lib64/qt6/bin/qml "$fixture/ClearanceTarget.qml" >"$scratch/client.log" 2>&1 &
client=$!
record "$scratch/client.log" 'UKE_CLEARANCE (612|640) false'
original=$(awk '/UKE_CLEARANCE/ {print $3; exit}' "$scratch/client.log")
timeout 4 "$pointer" mouse 400 598
record "$scratch/kwin.log" 'UKE_BLUR_BUTTON [0-9]+ [0-9]+'
record "$scratch/kwin.log" 'UKE_VK_KEYS [0-9]+ [0-9]+'
record "$scratch/client.log" 'UKE_CLEARANCE [0-5][0-9]{2} true'
resized=$(awk -v original="$original" '/UKE_CLEARANCE/ && $3 < original && $4 == "true" {print $3; exit}' "$scratch/client.log")
[[ -n $resized ]]
read -r blur_x blur_y < <(awk '/UKE_BLUR_BUTTON/ {print $3, $4; exit}' "$scratch/kwin.log")
read -r key_x key_y < <(awk '/UKE_VK_KEYS/ {print $3, $4; exit}' "$scratch/kwin.log")

timeout 4 "$pointer" touch "$blur_x" "$blur_y"
record "$scratch/kwin.log" 'ext_background_effect_manager_v1#[0-9]+\.capabilities\(1\)'
record "$scratch/kwin.log" 'ext_background_effect_surface_v1#[0-9]+\.set_blur_region\(wl_region#'
timeout 4 "$pointer" touch "$key_x" "$key_y"
record "$scratch/client.log" "UKE_CLEARANCE $resized true ğ"
timeout 4 "$pointer" mouse "$blur_x" "$blur_y"
record "$scratch/kwin.log" 'ext_background_effect_surface_v1#[0-9]+\.destroy\('
busctl --user set-property org.kde.KWin /VirtualKeyboard org.kde.kwin.VirtualKeyboard active b false
record "$scratch/client.log" "UKE_CLEARANCE $original true ğ"
printf 'KWin resized the focused editor from %s to %s, kept text input during blur, and restored its size.\n' "$original" "$resized"
SESSION
