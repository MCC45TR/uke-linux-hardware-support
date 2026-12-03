#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

service=org.senemos.Uke.USB1
object=/org/senemos/Uke/USB1

if [[ ${1-} == --bus ]]; then
    [[ $# == 3 ]]
    root=$2
    test_binary=$3
    export UKE_USB_CLASS_FIXTURE="$root"
    timeout -k 2s 20s "$test_binary" usb_fixture_service --ignored --nocapture > "$root/service.log" 2>&1 &
    server=$!
    trap 'kill "$server" 2>/dev/null || :; wait "$server" 2>/dev/null || :' EXIT
    found=0
    for attempt in {1..100}; do
        if busctl --user --no-pager --no-legend list | awk -v name="$service" '$1 == name { found=1 } END { exit !found }'; then
            found=1
            break
        fi
        kill -0 "$server" 2>/dev/null || { cat "$root/service.log"; exit 1; }
        sleep 0.05
    done
    test "$found" -eq 1
    busctl --user --timeout=2 --no-pager introspect "$service" "$object" "$service" > "$root/introspect"
    awk '$1 == ".GetState" && $2 == "method" && $3 == "-" && $4 == "s" { found=1 } END { exit !found }' "$root/introspect"
    test "$(awk '$2 == "method" { count++ } END { print count+0 }' "$root/introspect")" -eq 1

    snapshot() {
        busctl --user --timeout=2 --json=short call "$service" "$object" "$service" GetState |
            jq -e '.type == "s" and ((.data[0] | fromjson | .schema_id) == "org.uke.usb.observation.v1")' >/dev/null
    }
    snapshot
    printf 'manual-debug\n' > "$root/run/senemos-uke/usb-auto-state"
    busctl --user --timeout=2 --json=short call "$service" "$object" "$service" GetState |
        jq -e '(.data[0] | fromjson | .gadget_auto_reason) == "manual-debug"' >/dev/null
    truncate -s 4097 "$root/sys/class/typec/port0/data_role"
    if busctl --user --timeout=2 call "$service" "$object" "$service" GetState > "$root/error" 2>&1; then exit 1; fi
    grep -F 'Class attribute exceeds 4096 bytes' "$root/error"
    printf 'device\n' > "$root/sys/class/typec/port0/data_role"
    snapshot
    printf '%s\n' 'Rust USB private bus method, fresh snapshots and error recovery passed'
    exit 0
fi

[[ $# == 4 ]]
candidate=$(realpath "$1")
reference=$(realpath "$2")
test_binary=$(realpath "$3")
interposer=$(realpath "$4")
work=$(mktemp -d)
trap 'find "$work" -depth -delete' EXIT
fixture=$work/root
mkdir -p "$fixture"/{proc/sys/kernel,run/senemos-uke,sys/firmware/devicetree/base,sys/class/{typec,usb_role,udc,drm,power_supply},sys/bus/i2c/devices}
printf 'xiaomi,uke\0qcom,sm7675\0' > "$fixture/sys/firmware/devicetree/base/compatible"
printf '7.3.6-46-unstable\n' > "$fixture/proc/sys/kernel/osrelease"
printf 'automatic\n' > "$fixture/run/senemos-uke/usb-auto-state"
mkdir -p "$fixture/sys/class/typec/port1" "$fixture/sys/class/typec/port0/device" "$fixture/sys/class/usb_role/typec0" \
    "$fixture/sys/class/udc/fake" "$fixture/sys/class/drm/connector-DP-0" "$fixture/sys/class/drm/connector-DSI-0" \
    "$fixture/sys/bus/i2c/devices/wcd939x" "$fixture/sys/bus/i2c/devices/other"
ln -s /drivers/typec-controller "$fixture/sys/class/typec/port0/device/driver"
ln -s /drivers/wcd939x-usb-uke "$fixture/sys/bus/i2c/devices/wcd939x/driver"
printf '0x2\n' > "$fixture/sys/bus/i2c/devices/wcd939x/silicon_revision"
printf 'host\n' > "$fixture/sys/class/typec/port0/data_role"
printf 'source [sink]\n' > "$fixture/sys/class/typec/port0/power_role"
printf 'peripheral\n' > "$fixture/sys/class/usb_role/typec0/role"
printf 'configured\n' > "$fixture/sys/class/udc/fake/state"
printf 'a\"b\\c\n\200\377\n\0' > "$fixture/sys/class/udc/fake/function"
printf 'connected\n' > "$fixture/sys/class/drm/connector-DP-0/status"
printf '3840x2160\n1920x1080\n' > "$fixture/sys/class/drm/connector-DP-0/modes"
mkfifo "$fixture/sys/class/power_supply/sentinel"
normalize() {
    jq -Se 'select(.boottime_end_ms >= .boottime_start_ms) | del(.boottime_start_ms, .boottime_end_ms)' "$1"
}
compare() {
    timeout 3s "$candidate" --root "$fixture" > "$work/candidate.json"
    timeout 3s "$reference" --root "$fixture" > "$work/reference.json"
    normalize "$work/candidate.json" > "$work/candidate.norm"
    normalize "$work/reference.json" > "$work/reference.norm"
    cmp "$work/candidate.norm" "$work/reference.norm"
}
compare
jq -e '.target_identity_matches and (.is_live_measurement | not) and (.control_authorized | not) and
    (.classes.drm | length == 1) and (.classes.power_supply == []) and (.kms == null) and
    .wcd[0].cached_attributes.silicon_revision == "0x2"' "$work/candidate.json" >/dev/null
printf 'xiaomi,other\0qcom,sm7675\0' > "$fixture/sys/firmware/devicetree/base/compatible"
compare
jq -e '.target_identity_matches | not' "$work/candidate.json" >/dev/null
truncate -s 4097 "$fixture/sys/class/typec/port0/data_role"
if "$candidate" --root "$fixture" > "$work/error" 2>&1; then exit 1; fi
grep -F 'Class attribute exceeds 4096 bytes' "$work/error"
rm "$fixture/sys/class/typec/port0/data_role"
for number in {1..129}; do mkdir "$fixture/sys/class/typec/extra-$number"; done
if "$candidate" --root "$fixture" > "$work/error" 2>&1; then exit 1; fi
grep -F 'Class inventory exceeds 128 objects' "$work/error"
for number in {1..129}; do rmdir "$fixture/sys/class/typec/extra-$number"; done
for number in {1..64}; do
    mkdir "$fixture/sys/class/typec/extra-$number"
    head -c 4096 /dev/zero | tr '\000' x > "$fixture/sys/class/typec/extra-$number/data_role"
done
if "$candidate" --root "$fixture" > "$work/error" 2>&1; then exit 1; fi
grep -F 'Inventory exceeds 256 KiB' "$work/error"
for number in {1..64}; do
    rm "$fixture/sys/class/typec/extra-$number/data_role"
    rmdir "$fixture/sys/class/typec/extra-$number"
done
printf '%s\n' 'Rust USB class fixtures match the signed-source C++ inventory'

mkdir "$work/cards"
printf 'M' > "$work/cards/card4"
printf 'K' > "$work/cards/card7"
printf 'F' > "$work/cards/card0"
printf 'M' > "$work/cards/renderD128"
UKE_USB_KMS_FIXTURE="$work/cards" LD_PRELOAD="$interposer" "$test_binary" usb_cached_kms_fixture --ignored --nocapture
dbus-run-session -- bash "$0" --bus "$fixture" "$test_binary"
