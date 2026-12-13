#!/bin/bash
# SPDX-License-Identifier: MIT
# Use a private bus, configuration, data tree, output and Wayland socket.
set -euo pipefail
src=$(cd "$(dirname "$0")/.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
export XDG_CONFIG_HOME=$tmp/config XDG_DATA_HOME=$tmp/data XDG_RUNTIME_DIR=$tmp/run XDG_CACHE_HOME=$tmp/cache
export QT_FORCE_STDERR_LOGGING=1 WAYLAND_DISPLAY=uke-stage-test
unset DISPLAY WAYLAND_SOCKET QT_QPA_PLATFORM QT_IM_MODULE
dir=$XDG_DATA_HOME/kwin/scripts/ukestage
mkdir -m700 -p "$XDG_CONFIG_HOME" "$dir" "$XDG_RUNTIME_DIR" "$XDG_CACHE_HOME" "$XDG_DATA_HOME/kwin/effects"
cp -r "$src/script/." "$dir"
ln -s "$src/effect" "$XDG_DATA_HOME/kwin/effects/ukestageflow"
mv "$dir/contents/ui/main.qml" "$dir/contents/ui/Stage.qml"
cp "$src/tests/Session.qml" "$dir/contents/ui/main.qml"
printf '[Stage]\nSingle=true\n' >"$XDG_CONFIG_HOME/ukestagerc"
printf '[Plugins]\nukestageEnabled=true\nukestageflowEnabled=true\nsquashEnabled=false\n' >"$XDG_CONFIG_HOME/kwinrc"
timeout 20 dbus-run-session -- bash -eu -s -- "$tmp" <<'SESSION'
ulimit -c 0
kwin_wayland --virtual --width 1280 --height 800 --no-kactivities --no-lockscreen \
    --no-global-shortcuts --socket "$WAYLAND_DISPLAY" >"$1/kwin.log" 2>&1 &
pid=$!
trap 'kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true' EXIT
for i in {1..100}; do
    if qdbus-qt6 org.kde.KWin /Scripting isScriptLoaded ukestage 2>/dev/null | grep -qx true; then break; fi
    sleep 0.1
done
for n in 1 2 3; do
    konsole --separate --builtin-profile -e /usr/bin/sleep 18 >"$1/client-$n.log" 2>&1 &
    sleep 0.35
done
for i in {1..65}; do
    grep -Eq 'STAGE-FAIL|STAGE-PASS unload' "$1/kwin.log" && break
    sleep 0.1
done
grep -E 'STAGE-|ukestage|TypeError|ReferenceError|OpenGL renderer' "$1/kwin.log" || true
kill -0 "$pid"
qdbus-qt6 org.kde.KWin /Effects isEffectLoaded ukestageflow | grep -qx true
grep -q 'STAGE-PASS unload' "$1/kwin.log"
! grep -Eq 'STAGE-FAIL|TypeError|ReferenceError|ukestage.*(Error|Cannot)' "$1/kwin.log"
SESSION
