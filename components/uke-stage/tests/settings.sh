#!/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail
src=$(cd "$(dirname "$0")/.." && pwd)
build=$(realpath "$1")
cmake --build "$build" --target check-settings -j2
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
export XDG_CONFIG_HOME=$tmp/config XDG_DATA_HOME=$tmp/data XDG_RUNTIME_DIR=$tmp/run XDG_CACHE_HOME=$tmp/cache
export QML_IMPORT_PATH=$build/qml WAYLAND_DISPLAY=uke-stage-settings-test
unset DISPLAY WAYLAND_SOCKET QT_QPA_PLATFORM QT_IM_MODULE
mkdir -p -m700 "$XDG_CONFIG_HOME" "$XDG_DATA_HOME"/kwin/{scripts,effects} "$XDG_RUNTIME_DIR" "$XDG_CACHE_HOME"
ln -s "$src/stage" "$XDG_DATA_HOME/kwin/effects/ukestage"
ln -s "$src/effect" "$XDG_DATA_HOME/kwin/effects/ukestageflow"
printf '[Plugins]\nsquashEnabled=false\nmagiclampEnabled=true\n' >"$XDG_CONFIG_HOME/kwinrc"
timeout 20 dbus-run-session -- bash -eu -s -- "$build/check-settings" <<'SESSION'
export UKE_STAGE_PRIVATE_SESSION=1
kwin_wayland --virtual --no-lockscreen --no-global-shortcuts --no-kactivities --socket "$WAYLAND_DISPLAY" &
pid=$!
trap 'kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true' EXIT
check() {
    for i in {1..45}; do
        if [[ $(qdbus-qt6 org.kde.KWin /Effects isEffectLoaded ukestage 2>/dev/null) == "$1" &&
              $(qdbus-qt6 org.kde.KWin /Effects isEffectLoaded ukestageflow) == "$1" &&
              $(qdbus-qt6 org.kde.KWin /Effects isEffectLoaded magiclamp) == "$2" ]]; then
            echo "Settings passed, Stage $1 and Magic Lamp $2"
            return 0
        fi
        sleep 0.1
    done
    return 1
}
check false true
UKE_STAGE_ENABLE=1 "$1"
check true false
for value in Flat=false PreviewScale=120 MaxGroups=4 TransitionMs=210; do
    grep -Fxq "$value" "$XDG_CONFIG_HOME/ukestagerc"
done
unset UKE_STAGE_ENABLE
"$1"
check false true
SESSION
