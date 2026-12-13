#!/usr/bin/env bash
set -euo pipefail

probe=$(realpath -- "$1")
pointer=$(realpath -- "$2")
fixture=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
scratch=$(mktemp -d)
trap 'find "$scratch" -depth -delete' EXIT
install -d -m 700 "$scratch"/{config,data,cache,runtime}
printf '[Wayland]\nVirtualKeyboardMode=1\n' >"$scratch/config/kwinrc"
export XDG_CONFIG_HOME="$scratch/config" XDG_DATA_HOME="$scratch/data" XDG_CACHE_HOME="$scratch/cache"
export XDG_RUNTIME_DIR="$scratch/runtime" WAYLAND_DISPLAY=uke-setup-proof
export XDG_SEAT="${XDG_SEAT:-seat0}" QT_QUICK_BACKEND=software QT_NO_XDG_DESKTOP_PORTAL=1
export QT_FORCE_STDERR_LOGGING=1
export UKE_KWIN_ISOLATED_INPUT=1 UKE_TEST_VIRTUAL_KEYBOARD=1 UKE_KWIN_PANEL_QML="$fixture/ToolsPanel.qml"
unset DISPLAY WAYLAND_SOCKET QT_IM_MODULE QT_QPA_PLATFORM

dbus-run-session -- bash -s -- "$scratch" "$probe" "$pointer" "$fixture" <<'SESSION'
set -euo pipefail
scratch=$1 probe=$2 pointer=$3 fixture=$4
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
    for attempt in {1..50}; do
        grep -Fqs "$marker" "$file" && return 0
        sleep .1
    done
    printf 'Missing %s in %s\n' "$marker" "${file##*/}" >&2
    grep -E 'UKE_TOOLS_|[Ee]rror|^file://|input_panel_surface|commit_state|content_type' "$scratch/kwin.log" | tail -24 >&2 || true
    tail -n 22 "$file" >&2
    tail -n 18 "$scratch/kwin.log" >&2
    return 1
}
visibility() {
    for attempt in {1..50}; do
        if [[ $(busctl --user get-property org.kde.KWin /VirtualKeyboard org.kde.kwin.VirtualKeyboard visible) == "b $1" ]]; then
            return 0
        fi
        sleep .1
    done
    printf 'Expected panel visibility %s\n' "$1" >&2
    tail -n 20 "$scratch/kwin.log" >&2
    return 1
}
for attempt in {1..50}; do
    [[ -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ]] && break
    kill -0 "$kwin"
    sleep .1
done
test -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY"
QT_QPA_PLATFORM=wayland timeout --kill-after=2s 30s /usr/lib64/qt6/bin/qml "$fixture/ToolsTarget.qml" >"$scratch/client.log" 2>&1 &
client=$!
record "$scratch/kwin.log" 'UKE_TOOLS_HEIGHT 40'
visibility true
"$pointer" mouse 34 620
record "$scratch/client.log" 'UKE_TOOLS_CANDIDATE'
"$pointer" mouse 775 620
"$pointer" mouse 26 620
record "$scratch/client.log" 'UKE_TOOLS_EMOJI'
"$pointer" touch 400 300
record "$scratch/client.log" 'UKE_TOOLS_PASSWORD'
visibility false
"$pointer" touch 400 200
visibility true
printf 'Physical-keyboard bar suggests and replaces text, inserts emoji, hides on password, and reopens on ordinary focus.\n'
SESSION
