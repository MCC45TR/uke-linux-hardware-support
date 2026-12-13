#!/usr/bin/env bash
set -euo pipefail

probe=$(realpath -- "$1")
pointer=$(realpath -- "$2")
launcher=$(realpath -- "$3")
fixture=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
scratch=$(mktemp -d)
trap 'find "$scratch" -depth -delete' EXIT
install -d -m 700 "$scratch"/{config,data,cache,runtime}
printf '[Wayland]\nVirtualKeyboardMode=1\n' >"$scratch/config/kwinrc"
printf '[Layout]\nUse=true\nLayoutList=tr,us\n' >"$scratch/config/kxkbrc"
export XDG_CONFIG_HOME="$scratch/config" XDG_DATA_HOME="$scratch/data" XDG_CACHE_HOME="$scratch/cache"
export XDG_RUNTIME_DIR="$scratch/runtime" WAYLAND_DISPLAY=uke-setup-proof
export QT_FORCE_STDERR_LOGGING=1 QT_QUICK_BACKEND=software QT_NO_XDG_DESKTOP_PORTAL=1
export UKE_KWIN_ISOLATED_INPUT=1 UKE_TEST_VIRTUAL_KEYBOARD=1 UKE_KWIN_PANEL_QML="$fixture/DesktopPanelProbe.qml"
unset DISPLAY WAYLAND_SOCKET QT_IM_MODULE QT_QPA_PLATFORM XDG_SEAT

dbus-run-session -- bash -s -- "$scratch" "$probe" "$pointer" "$launcher" "$fixture" <<'SESSION'
set -euo pipefail
scratch=$1 probe=$2 pointer=$3 launcher=$4 fixture=$5
WAYLAND_DEBUG=server kwin_wayland --virtual --width 800 --height 640 --socket "$WAYLAND_DISPLAY" \
    --no-lockscreen --no-global-shortcuts --no-kactivities --inputmethod "$probe" >"$scratch/kwin.log" 2>&1 &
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
    local file=$1 pattern=$2
    for attempt in {1..50}; do
        grep -Eqs "$pattern" "$file" && return 0
        sleep .1
    done
    printf 'Missing %s in %s.\n' "$pattern" "${file##*/}" >&2
    grep -E 'UKE_PC|layer_surface|fake_input|keyboard_key|TypeError|^file:' "$scratch/kwin.log" | tail -25 >&2 || true
    grep -E 'UKE_PC|\.axis\(|\.key\(|\.button\(' "$file" | tail -18 >&2 || true
    return 1
}

for attempt in {1..50}; do
    [[ -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ]] && break
    kill -0 "$kwin"
    sleep .1
done
test -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY"
QT_QPA_PLATFORM=wayland WAYLAND_DEBUG=1 timeout --kill-after=2s 35s \
    /usr/lib64/qt6/bin/qml "$fixture/DesktopTarget.qml" >"$scratch/client.log" 2>&1 &
client=$!
record "$scratch/kwin.log" 'get_input_panel_surface\('
record "$scratch/client.log" 'wl_keyboard#[0-9]+\.enter\('
"$launcher" --desktop
record "$scratch/kwin.log" 'UKE_PC_POSITIONS ğ '
read -r _ shift_x shift_y letter_x letter_y f5_x f5_y ctrl_x ctrl_y a_x a_y pad_x pad_y right_x right_y dock_x dock_y <<<"$(sed -n 's/^.*UKE_PC_POSITIONS //p' "$scratch/kwin.log" | tail -1)"
printf 'PC controls Shift (%s,%s), Turkish key (%s,%s), F5 (%s,%s), Ctrl (%s,%s), A (%s,%s), touchpad (%s,%s), right button (%s,%s), Dock (%s,%s)\n' \
    "$shift_x" "$shift_y" "$letter_x" "$letter_y" "$f5_x" "$f5_y" "$ctrl_x" "$ctrl_y" "$a_x" "$a_y" "$pad_x" "$pad_y" "$right_x" "$right_y" "$dock_x" "$dock_y"

"$pointer" touch "$f5_x" "$f5_y"
record "$scratch/client.log" 'UKE_PC_F5'
"$pointer" chord "$shift_x" "$shift_y" "$letter_x" "$letter_y"
record "$scratch/client.log" 'UKE_PC_SHIFT_TEXT'
"$pointer" chord "$ctrl_x" "$ctrl_y" "$a_x" "$a_y"
record "$scratch/client.log" 'UKE_PC_CTRL_SELECTION'
"$pointer" mouse 172 95
"$pointer" touch-drag "$pad_x" "$pad_y" "$((pad_x+34))" "$pad_y"
record "$scratch/kwin.log" 'org_kde_kwin_fake_input#[0-9]+\.pointer_motion\([1-9]'
"$pointer" touch "$right_x" "$right_y"
record "$scratch/client.log" 'UKE_PC_RIGHT_CLICK'
"$pointer" scroll "$pad_x" "$pad_y" "$pad_x" "$((pad_y-22))"
record "$scratch/client.log" 'UKE_PC_SCROLL'

layouts=(busctl --user call org.kde.keyboard /Layouts org.kde.KeyboardLayouts)
test "$("${layouts[@]}" setLayout u 1)" = 'b true'
record "$scratch/kwin.log" 'UKE_PC_POSITIONS \[ '
"$pointer" touch "$dock_x" "$dock_y"
record "$scratch/kwin.log" 'org_kde_kwin_fake_input#[0-9]+\.destroy\('
printf 'The PC keyboard sent F5, Shift+Ğ and Ctrl+A to the focused application. The touchpad moved the pointer, right-clicked and scrolled. Plasma layout changes updated the keycaps.\n'
SESSION
