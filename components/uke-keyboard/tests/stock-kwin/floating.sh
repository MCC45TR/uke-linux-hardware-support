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
export XDG_CONFIG_HOME="$scratch/config" XDG_DATA_HOME="$scratch/data" XDG_CACHE_HOME="$scratch/cache"
export XDG_RUNTIME_DIR="$scratch/runtime" WAYLAND_DISPLAY=uke-setup-proof
export QT_FORCE_STDERR_LOGGING=1 QT_QUICK_BACKEND=software QT_NO_XDG_DESKTOP_PORTAL=1
export UKE_KWIN_ISOLATED_INPUT=1 UKE_TEST_VIRTUAL_KEYBOARD=1 UKE_KWIN_PANEL_QML="$fixture/FloatingPanelProbe.qml"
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
    local file=$1 marker=$2
    for attempt in {1..45}; do
        grep -Fqs "$marker" "$file" && return 0
        sleep .1
    done
    printf 'Missing %s in %s.\n' "$marker" "${file##*/}" >&2
    grep -E 'UKE_.*(FLOAT|DOCK)|layer_surface|TypeError|^file:' "$scratch/kwin.log" | tail -25 >&2 || true
    tail -n 10 "$file" >&2
    return 1
}
visibility() {
    busctl --user get-property org.kde.KWin /VirtualKeyboard org.kde.kwin.VirtualKeyboard visible
}
wait_visibility() {
    for attempt in {1..45}; do
        [[ $(visibility) == "b $1" ]] && return 0
        sleep .1
    done
    printf 'Expected dock visibility %s.\n' "$1" >&2
    grep -E 'UKE_.*(FLOAT|DOCK)|layer_surface.*(destroy|set_|configure)|input_panel_surface|TypeError|^file:' "$scratch/kwin.log" | tail -32 >&2 || true
    local surface
    surface=$(sed -nE 's/.*get_input_panel_surface\([^,]+, (wl_surface#[0-9]+)\).*/\1/p' "$scratch/kwin.log" | head -1)
    if [[ -n $surface ]]; then
        grep -F "$surface." "$scratch/kwin.log" | tail -20 >&2 || true
    fi
    busctl --user introspect org.kde.KWin /VirtualKeyboard org.kde.kwin.VirtualKeyboard >&2
    return 1
}
wait_geometry() {
    local count=$1
    for attempt in {1..45}; do
        if (( $(grep -c 'UKE_FLOAT_GEOMETRY ' "$scratch/kwin.log" || true) >= count )); then
            return 0
        fi
        sleep .1
    done
    grep -E 'UKE_FLOAT_GEOMETRY|set_margin|set_size|TypeError' "$scratch/kwin.log" | tail -25 >&2 || true
    return 1
}
read_geometry() {
    read -r gx gy gw gh key_x key_y move_x move_y size_x size_y dock_x dock_y <<<"$(sed -n 's/^.*UKE_FLOAT_GEOMETRY //p' "$scratch/kwin.log" | tail -1)"
    printf 'Visible floating geometry %s %s %s %s\n' "$gx" "$gy" "$gw" "$gh"
}

for attempt in {1..50}; do
    [[ -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ]] && break
    kill -0 "$kwin"
    sleep .1
done
test -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY"
QT_QPA_PLATFORM=wayland WAYLAND_DEBUG=1 timeout --kill-after=2s 34s \
    /usr/lib64/qt6/bin/qml "$fixture/FloatingTarget.qml" >"$scratch/client.log" 2>&1 &
client=$!
record "$scratch/kwin.log" 'get_input_panel_surface('
record "$scratch/client.log" '.enable('
wait_visibility false
"$launcher" --float
record "$scratch/kwin.log" 'UKE_FLOAT_GEOMETRY '
wait_visibility false
read_geometry
original_x=$gx original_y=$gy original_width=$gw
"$pointer" touch-drag "$move_x" "$move_y" "$((move_x+55))" "$((move_y-140))"
wait_geometry 2
read_geometry
(( gx == original_x + 55 && gy == original_y - 140 ))
# A margin request on its own does not move a layer. Require intermediate
# commits on the keyboard itself, while the finger is still on the handle.
awk '
    /get_layer_surface\(.*"uke-floating-keyboard"/ {
        split($0, parts, ", ")
        split(parts[1], names, " ")
        layer = names[length(names)]
        surface = parts[2]
    }
    /wl_touch#.*\.down\(/ { touching = 1 }
    /wl_touch#.*\.up\(/ { touching = pending = 0 }
    touching && layer && index($0, layer ".set_margin(") { pending = 1 }
    pending && index($0, surface ".commit()") { updates++; pending = 0 }
    END { exit updates < 2 }
' "$scratch/kwin.log" || { echo "No live keyboard movement before release" >&2; exit 1; }
for decision in cancel accept; do
    count=$(grep -c 'UKE_FLOAT_GEOMETRY ' "$scratch/kwin.log")
    "$pointer" touch "$size_x" "$size_y"
    record "$scratch/kwin.log" 'UKE_FLOAT_RESIZE '
    read -r edge_x edge_y accept_x accept_y cancel_x cancel_y <<<"$(sed -n 's/^.*UKE_FLOAT_RESIZE //p' "$scratch/kwin.log" | tail -1)"
    "$pointer" touch-drag "$edge_x" "$edge_y" "$((edge_x+45))" "$edge_y"
    if [[ $decision == cancel ]]; then
        "$pointer" touch "$cancel_x" "$cancel_y"
        expected=$original_width
    else
        "$pointer" touch "$((accept_x+45))" "$accept_y"
        expected=$((original_width+45))
    fi
    wait_geometry "$((count+1))"
    read_geometry
    (( gw == expected ))
done
"$pointer" touch "$key_x" "$key_y"
record "$scratch/client.log" 'uke-panel-first-key-received'
"$pointer" touch "$dock_x" "$dock_y"
wait_visibility true
record "$scratch/kwin.log" 'UKE_DOCK_HIDE '
read -r hide_x hide_y <<<"$(sed -n 's/^.*UKE_DOCK_HIDE //p' "$scratch/kwin.log" | tail -1)"
"$pointer" hold "$hide_x" "$hide_y"
record "$scratch/kwin.log" 'UKE_DOCK_FLOAT '
read -r float_x float_y <<<"$(sed -n 's/^.*UKE_DOCK_FLOAT //p' "$scratch/kwin.log" | tail -1)"
count=$(grep -c 'UKE_FLOAT_GEOMETRY ' "$scratch/kwin.log")
"$pointer" touch "$float_x" "$float_y"
wait_geometry "$((count+1))"
wait_visibility false
read_geometry
(( gw == original_width + 45 ))
"$pointer" touch "$key_x" "$key_y"
status=0
wait "$client" || status=$?
client=
test "$status" = 42
printf 'Opened by launcher and button, moved, resized, docked, reopened, and typed twice without losing editor focus.\n'
SESSION
