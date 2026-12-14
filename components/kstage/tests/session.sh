#!/bin/bash
# SPDX-License-Identifier: MIT
# Use a private bus, configuration, data tree, output and Wayland socket.
set -euo pipefail
src=$(cd "$(dirname "$0")/.." && pwd)
tmp=$(mktemp -d)
trap 'sleep 0.6; rm -rf --one-file-system -- "$tmp"' EXIT
export XDG_CONFIG_HOME=$tmp/config XDG_DATA_HOME=$tmp/data XDG_RUNTIME_DIR=$tmp/run XDG_CACHE_HOME=$tmp/cache
export QT_FORCE_STDERR_LOGGING=1 WAYLAND_DISPLAY=kstage-test
unset DISPLAY WAYLAND_SOCKET QT_QPA_PLATFORM QT_IM_MODULE
dir=$XDG_DATA_HOME/kwin/effects/ukestage
mkdir -m700 -p "$XDG_CONFIG_HOME" "$dir" "$XDG_RUNTIME_DIR" "$XDG_CACHE_HOME" "$XDG_DATA_HOME/kwin/effects"
cp -r "$src/stage/." "$dir"
ln -s "$src/effect" "$XDG_DATA_HOME/kwin/effects/ukestageflow"
sed -i "s/Stage { id: stageController }/property var stageController: testController.item\n    Session { id: testController; property var testScene: scene }/" "$dir/contents/ui/main.qml"
sed -i '/^    id: root$/a\    property alias testStrips: strips' "$dir/contents/ui/Stage.qml"
sed -i '/^    id: root$/a\    property alias testEdge: touchEdgeHandler' "$dir/contents/ui/Stage.qml"
sed -i '/^    id: root$/a\    property alias testAttention: attentionOutlines' "$dir/contents/ui/Stage.qml"
sed -i '/^    id: outline$/a\    property alias testPulse: pulse' "$dir/contents/ui/AttentionWindow.qml"
sed -i '/^    id: overview$/a\    property alias testSections: sections\n    property alias testDisplayMap: displayMap' "$dir/contents/ui/Overview.qml"
sed -i '/^    id: strip$/a\    property alias testMenu: menu' "$dir/contents/ui/Strip.qml"
sed -i '/^    id: strip$/a\    property alias testCards: cards\n    property alias testPark: parkGroup\n    property alias testDetach: detachWindow\n    property alias testParkLabel: parkGroup.labelItem' "$dir/contents/ui/Strip.qml"
sed -i '/^    id: strip$/a\    property alias testViewport: viewport' "$dir/contents/ui/Strip.qml"
sed -i '/^    id: strip$/a\    property alias testShelf: shelf' "$dir/contents/ui/Strip.qml"
sed -i '/^                id: card$/a\                property alias testPile: pile\n                property alias testPair: pair' "$dir/contents/ui/Strip.qml"
sed -i '/^                id: card$/a\                property alias testBadges: badges' "$dir/contents/ui/Strip.qml"
fixture=Session
if [[ ${1:-} == --workspace ]]; then fixture=WorkspaceScope; fi
if [[ ${1:-} == --native-feel ]]; then fixture=NativeFeel; fi
if [[ ${1:-} == --continuity ]]; then fixture=Continuity; fi
if [[ ${1:-} == --stage-tools ]]; then fixture=StageTools; fi
if [[ ${1:-} == --attention ]]; then fixture=Attention; fi
if [[ ${1:-} == --startup ]]; then fixture=Startup; fi
export KSTAGE_DISTINCT=0
if [[ ${1:-} == --workspace || ${1:-} == --native-feel || ${1:-} == --continuity ]]; then export KSTAGE_DISTINCT=1; fi
if [[ ${1:-} == --merge ]]; then fixture=Merge; export KSTAGE_DISTINCT=1; fi
if [[ ${1:-} == --motion ]]; then fixture=Motion; export KSTAGE_DISTINCT=1; fi
if [[ ${1:-} == --tilt ]]; then fixture=Tilt; export KSTAGE_DISTINCT=1; fi
if [[ ${1:-} == --stage-tools ]]; then export KSTAGE_DISTINCT=1; fi
if [[ ${1:-} == --attention ]]; then export KSTAGE_DISTINCT=1; fi
export KSTAGE_FIXTURE=$fixture
export KSTAGE_OUTPUTS=1
if [[ ${1:-} == --native-feel ]]; then export KSTAGE_OUTPUTS=2; fi
if [[ ${1:-} == --two-displays ]]; then fixture=Displays; export KSTAGE_OUTPUTS=2; fi
cp "$src/tests/$fixture.qml" "$dir/contents/ui/Session.qml"
printf '[Stage]\nSingle=true\nPreviewScale=120\nMaxGroups=4\nTransitionMs=210\nSpacing=18\nTilt=44\n' >"$XDG_CONFIG_HOME/ukestagerc"
if [[ $KSTAGE_FIXTURE != Startup ]]; then printf 'SeparateOnStart=false\n' >>"$XDG_CONFIG_HOME/ukestagerc"; fi
cat >"$XDG_CONFIG_HOME/kglobalshortcutsrc" <<'KEYS'
[kwin]
UkeStageDetach=Meta+Alt+Left,none,Detach
UkeStageNext=Meta+Alt+Tab,none,Previous
UkeStageToggle=Ctrl+Alt+F19,none,Toggle
KEYS
export KSTAGE_EFFECT_ENABLED=true
if [[ $KSTAGE_FIXTURE == Startup ]]; then KSTAGE_EFFECT_ENABLED=false; fi
printf '[Plugins]\nukestageEnabled=%s\nukestageflowEnabled=true\nsquashEnabled=false\n[Wayland]\nInputMethod=\n' "$KSTAGE_EFFECT_ENABLED" >"$XDG_CONFIG_HOME/kwinrc"
if [[ $KSTAGE_FIXTURE == Attention ]]; then
    printf '[General]\nAccentColor=231,48,129\n[Colors:Window]\nDecorationFocus=231,48,129\n[Colors:View]\nDecorationFocus=231,48,129\n[Colors:Selection]\nBackgroundNormal=105,37,71\n' >"$XDG_CONFIG_HOME/kdeglobals"
fi
timeout 20 dbus-run-session -- bash -eu -s -- "$tmp" <<'SESSION'
ulimit -c 0
kwin_wayland --virtual --output-count "$KSTAGE_OUTPUTS" --width 1280 --height 800 --no-kactivities --no-lockscreen \
    --socket "$WAYLAND_DISPLAY" >"$1/kwin.log" 2>&1 &
pid=$!
trap 'kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true' EXIT
for i in {1..100}; do
    if qdbus-qt6 org.kde.KWin /Effects isEffectLoaded ukestage 2>/dev/null | grep -qx "$KSTAGE_EFFECT_ENABLED"; then break; fi
    sleep 0.1
done
for n in 1 2 3; do
    args=()
    if [[ $KSTAGE_DISTINCT == 1 ]]; then args=(--desktopfile "kstage-test-$n"); fi
    konsole --separate --builtin-profile "${args[@]}" -e /usr/bin/sleep 18 >"$1/client-$n.log" 2>&1 &
    sleep 0.35
done
if [[ $KSTAGE_FIXTURE == Startup ]]; then
    konsole --separate --builtin-profile --desktopfile kdesystemsettings -e /usr/bin/sleep 18 >"$1/settings.log" 2>&1 &
    sleep .7
    qdbus-qt6 org.kde.KWin /Effects loadEffect ukestage | grep -qx true
fi
binding() {
    busctl --user call org.kde.kglobalaccel /kglobalaccel org.kde.KGlobalAccel shortcutKeys as 4 kwin "$1" "" ""
}
[[ $(binding UkeStageDetach) == "a(ai) 0" ]]
[[ $(binding UkeStageNext) == "a(ai) 0" ]]
[[ $(binding UkeStageToggle) == "a(ai) 1 4 $((0x0c000000 + 0x01000042)) 0 0 0" ]]
[[ $(binding 'Switch Window Left') == "a(ai) 1 4 419430418 0 0 0" ]]
echo "STAGE-PASS shortcut-migration"
if [[ $KSTAGE_FIXTURE == Tilt ]]; then
    wait_tilt() {
        for i in {1..40}; do
            if grep -q "STAGE-PASS $1" "$2/kwin.log"; then return; fi
            sleep .1
        done
        tail -35 "$2/kwin.log"
        return 1
    }
    wait_tilt shared-tilt-default "$1"
    wait_tilt shared-tilt-while-hovering "$1"
    wait_tilt touch-straightens-one-card "$1"
    kwriteconfig6 --file ukestagerc --group Stage --key SharedTilt --type bool --notify false
    wait_tilt individual-tilt-from-settings "$1"
    kwriteconfig6 --file ukestagerc --group Stage --key SharedTilt --type bool --notify true
fi
if [[ $KSTAGE_FIXTURE == NativeFeel ]]; then
    await_marker() {
        for attempt in {1..70}; do
            if grep -q "STAGE-PASS $1" "$2/kwin.log"; then return; fi
            if grep -q STAGE-FAIL "$2/kwin.log"; then break; fi
            sleep .1
        done
        tail -40 "$2/kwin.log"
        return 1
    }
    await_marker disable-secondary-now "$1"
    secondary=$(kscreen-doctor -j | jq -er '.outputs | sort_by(.priority) | .[1].name')
    kscreen-doctor "output.$secondary.disable"
    await_marker enable-secondary-now "$1"
    kscreen-doctor "output.$secondary.enable"
    await_marker rotate-secondary-now "$1"
    kscreen-doctor "output.$secondary.rotation.left"
    await_marker disable-without-return-now "$1"
    kscreen-doctor "output.$secondary.disable"
    await_marker enable-without-return-now "$1"
    kscreen-doctor "output.$secondary.enable"
    await_marker slow-motion-now "$1"
    kwriteconfig6 --file kdeglobals --group KDE --key AnimationDurationFactor --notify 2
    await_marker disable-motion-now "$1"
    kwriteconfig6 --file kdeglobals --group KDE --key AnimationDurationFactor --notify 0
fi
for i in {1..150}; do
    grep -Eq 'STAGE-FAIL|STAGE-PASS unload' "$1/kwin.log" && break
    sleep 0.1
done
grep -E 'STAGE-|ukestage|TypeError|ReferenceError|OpenGL renderer' "$1/kwin.log" || true
kill -0 "$pid"
qdbus-qt6 org.kde.KWin /Effects isEffectLoaded ukestageflow | grep -qx true
grep -q 'STAGE-PASS unload' "$1/kwin.log"
! grep -Eq 'STAGE-FAIL|TypeError|ReferenceError|ukestage.*(Error|Cannot)' "$1/kwin.log"
SESSION
