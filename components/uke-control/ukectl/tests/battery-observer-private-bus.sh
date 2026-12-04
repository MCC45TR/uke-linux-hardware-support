#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail

binary=$(realpath -e -- "$1")
address=${DBUS_SESSION_BUS_ADDRESS:?A private dbus-run-session is required}
[[ ! -e /sys/class/power_supply/qcom-battmgr-bat ]]
workspace=$(mktemp -d)
pid=
cleanup() {
    if [[ -n $pid ]] && kill -0 "$pid" 2>/dev/null; then
        kill -TERM "$pid"
        wait "$pid" || :
    fi
    find "$workspace" -depth -delete
}
trap cleanup EXIT
DBUS_SYSTEM_BUS_ADDRESS="$address" "$binary" --daemon > "$workspace/service.log" 2>&1 &
pid=$!
bus=(busctl --address="$address" --timeout=1 --json=short)
name=org.senemos.Uke.Battery1
object=/org/senemos/Uke/Battery1
method() {
    "${bus[@]}" call "$name" "$object" "$name" "$1" | jq -ce '.data[0] | fromjson'
}

fail() {
    printf '%s\n' "$1" >&2
    for label in service method capabilities snapshot; do
        if [[ -s $workspace/$label.log ]]; then tail -n 12 "$workspace/$label.log" >&2; fi
    done
    exit 1
}

ready=
for ((attempt=0; attempt<50; attempt++)); do
    if method GetCapabilities > "$workspace/capabilities.log" 2> "$workspace/method.log"; then
        ready=yes
        break
    fi
    sleep 0.05
done
[[ $ready == yes ]] || fail 'Battery1 never returned a capabilities reply'
jq -e '.schema_version == 1 and .read_only and (.battery_setters | not)
    and (.automatic_transport_recovery | not)' "$workspace/capabilities.log" >/dev/null \
    || fail 'Battery1 capability JSON differs from the read-only contract'
if "${bus[@]}" call "$name" "$object" "$name" Negotiate >/dev/null 2>&1; then
    fail 'Battery1 unexpectedly implemented a negotiation method'
fi

method GetSnapshot > "$workspace/snapshot.log" 2> "$workspace/method.log" \
    || fail 'Battery1 initial snapshot call failed'
jq -e '.status == "collecting" and .fields == {}' "$workspace/snapshot.log" >/dev/null \
    || fail 'Battery1 did not begin with the expected collecting snapshot'
ready=
for ((attempt=0; attempt<50; attempt++)); do
    if method GetSnapshot > "$workspace/snapshot.log" 2> "$workspace/method.log" \
        && jq -e '.kind == "uke_battery_snapshot" and .status == "provider_unverified"
        and (.provider_verified | not)' "$workspace/snapshot.log" >/dev/null; then
        ready=yes
        break
    fi
    sleep 0.05
done
[[ $ready == yes ]] || fail 'Battery1 did not publish the requested observer snapshot'

kill -TERM "$pid" || fail 'Battery1 exited before the termination test'
wait "$pid" || fail 'Battery1 did not exit cleanly after SIGTERM'
pid=
printf '%s\n' 'Rust Battery1 private bus passed capability, demand, refusal and clean stop checks'
