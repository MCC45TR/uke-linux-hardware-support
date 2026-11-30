#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail

[[ $# == 1 && -d $1 ]]
root=$(realpath -e -- "$1")
udevadm verify "$root/usr/lib/udev/rules.d/99-uke-speaker-discovery.rules"
helper=$root/usr/libexec/uke-control/uke-speaker-discovery
fixture=$(mktemp -d)
trap 'rm -rf -- "$fixture"' EXIT
card=$fixture/sys/devices/platform/sound-uke/sound/card7

# The production helper uses fixed system paths. Substitute only those roots.
mkdir -p "$card/controlC7" "$fixture/sys/class/sound"
ln -s "$card/controlC7" "$fixture/sys/class/sound/controlC7"
printf '%s\n' POCOPadX1 > "$card/id"
printf '%s\n' 38fa92fb-9b72-4424-bc17-501d6dcd376f > "$fixture/uuid"
: > "$card/uevent"
sed -e "s|/sys/devices/|$fixture/sys/devices/|" \
    -e "s|/sys/class/|$fixture/sys/class/|" \
    -e "s|/proc/sys/kernel/random/uuid|$fixture/uuid|" "$helper" > "$fixture/trigger"

bash "$fixture/trigger" controlC7
grep -Fx 'change 38fa92fb-9b72-4424-bc17-501d6dcd376f UkeSpeakerReady=1' "$card/uevent"
: > "$card/uevent"
bash "$fixture/trigger" controlC8
printf '%s\n' External > "$card/id"
bash "$fixture/trigger" controlC7
test ! -s "$card/uevent"
result=0
bash "$fixture/trigger" 'controlC7/uevent' || result=$?
[[ $result == 64 ]]

rules=$root/usr/lib/udev/rules.d
device=/sys/devices/platform/sound-uke/sound/card7
cat > "$fixture/card" <<'MOCK'
P: /devices/platform/sound-uke
E: SUBSYSTEM=platform

P: /devices/platform/sound-uke/sound/card7
E: SUBSYSTEM=sound
A: id=POCOPadX1\n

P: /devices/platform/sound-uke/sound/card7/controlC7
E: SUBSYSTEM=sound
E: DEVNAME=/dev/snd/controlC7
E: DEVTYPE=sound_control
A: dev=116:21\n
N: snd/controlC7
MOCK
sed '/^A: id=POCOPadX1/i E: SYNTH_ARG_UkeSpeakerReady=1' "$fixture/card" > "$fixture/released"
sed 's/POCOPadX1/External/' "$fixture/card" > "$fixture/external"

test_event() {
    local label=$1 card_fixture=$2 action=$3 path=$4
    umockdev-run --device="$fixture/$card_fixture" -- bash -s -- "$action" "$rules" "$path" "$label" \
        > "$fixture/$label.json" 2> "$fixture/$label.log" <<'MOCK'
set -Eeuo pipefail
[[ -n $UMOCKDEV_DIR && -d $UMOCKDEV_DIR/sys ]]
if [[ $4 == online ]]; then
    mkdir -p "$UMOCKDEV_DIR/run/udev/data"
    printf 'I:15876367\nE:SOUND_INITIALIZED=1\nV:1\n' > "$UMOCKDEV_DIR/run/udev/data/+sound:card7"
fi
exec udevadm test --action="$1" --extra-rules-dir="$2" --json=short "$3"
MOCK
}
initialized() {
    jq -e 'any(.properties[]; . == "SOUND_INITIALIZED=1")' "$fixture/$1.json" >/dev/null
}

test_event cold card change "$device"
jq -e 'all(.properties[]; . != "SOUND_INITIALIZED=1")' "$fixture/cold.json" >/dev/null
test_event release released change "$device"
initialized release
test_event other external change "$device"
initialized other
test_event online card change "$device"
initialized online
test_event control card add "$device/controlC7"
jq -e 'any(.properties[];
    startswith("SYSTEMD_WANTS=") and
    contains("uke-speaker-discovery@controlC7.service") and
    contains("uke-speaker-provision@controlC7.service"))' "$fixture/control.json" >/dev/null
printf '%s\n' 'Fedora udev discovery lifecycle checks passed.'
