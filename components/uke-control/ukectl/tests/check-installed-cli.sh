#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail

[[ ( $# == 2 || $# == 3 || ( $# == 4 && $4 == --integrated-terminal ) ) && $(uname -m) == aarch64 ]]
root=$(realpath -- "$1")
version=$2
native=$root/usr/bin/ukectl
legacy=${3:-$root/usr/bin/uke-control}
legacy_dir=$(dirname -- "$(realpath -- "$legacy")")
[[ -x $native && -x $legacy ]]
if [[ $# == 4 ]]; then
    entry=$root/usr/bin/uke-control
    terminal=$root/usr/bin/uke-control-tui
    [[ -x $entry && ! -L $entry && ! $legacy -ef $entry ]]
    [[ $(readlink -- "$native") == uke-control && $entry -ef $native ]]
    [[ $(readlink -- "$terminal") == uke-control && $entry -ef $terminal ]]
else
    [[ ! -L $native ]]
fi
readelf -h "$native" | grep -F AArch64
linkage=$(readelf -d "$native")
for library in libdrm libdisplay-info libsystemd; do
    grep -Fq "$library.so." <<< "$linkage"
done
if grep -Eq 'libuke-control|libstdc[+][+]|libQt|libgtk' <<< "$linkage"; then
    printf 'The installed Rust command links against the previous application runtime\n' >&2
    exit 1
fi

work=$(mktemp -d)
trap 'rm -r -- "$work"' EXIT
legacy_cli() {
    LD_LIBRARY_PATH="$legacy_dir:$root/usr/lib64:$root/usr/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" "$legacy" "$@"
}
if [[ $# == 4 ]]; then
    grep -Fq libncursesw.so. <<< "$linkage"
    [[ $("$terminal" --version) == "uke-control $version" ]]
    cmp <("$native" --json --version) <("$entry" --json --version)
    "$entry" tui --help | grep -F -- '--fixture FILE'
    "$native" video iris-record --help | grep -F -- '--rotate 0|90|180|270'
    rc=0
    "$native" video iris-record "$work/invalid.mkv" --rotate 45 2>"$work/iris-error" || rc=$?
    [[ $rc == 64 && ! -e $work/invalid.mkv ]]
    grep -F 'Iris rotation must be 0, 90, 180 or 270 degrees' "$work/iris-error"
    printf 'PASS: the native CLI and terminal aliases share the Uke Control executable\n'
    if [[ $version == 3.* ]]; then
        for name in packages tests ssc-discovery ssc-sample uke-content-refresh uke-iris-record; do
            alias=$root/usr/libexec/uke-control/$name
            [[ $(readlink -- "$alias") == ../../bin/uke-control && $entry -ef $alias ]]
        done
        manager=$root/usr/libexec/uke-control/layout-manager
        [[ -x $manager && ! -L $manager ]]
        helper_linkage=$(readelf -d "$manager")
        if grep -Eq 'libuke-control|libstdc[+][+]|libQt|libgtk' <<< "$helper_linkage"; then
            printf 'The installed layout manager links against the previous application runtime\n' >&2
            exit 1
        fi
        for library in libuke-control.so.0 libuke-control-client.so.1 libuke-control-client.so; do
            [[ ! -e $root/usr/lib64/$library && ! -L $root/usr/lib64/$library ]]
        done
        "$root/usr/libexec/uke-control/tests" --self-test
        printf 'PASS: the installed private entry points use the Rust runtime and the C++ client libraries are absent\n'
    fi
elif [[ $# == 3 ]]; then
    delegated=$root/usr/bin/uke-control
    [[ -x $delegated && ! -L $delegated ]]
    if cmp -s "$delegated" "$legacy"; then
        printf 'The package installed the legacy frontend instead of the delegated frontend\n' >&2
        exit 1
    fi
    symbols=$(readelf -Ws "$delegated")
    grep -Eq '[[:space:]]fexecve(@GLIBC_[[:digit:].]+)?([[:space:]]|$)' <<< "$symbols"
    LD_LIBRARY_PATH="$root/usr/lib64:$root/usr/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" \
        "$delegated" --json --version |
        jq -e --arg version "$version" '.program == "uke-control" and .version == $version' >/dev/null
fi
"$native" --json --version | jq -e --arg version "$version" '.program == "uke-control" and .version == $version' >/dev/null
"$native" --json --self-test | jq -e '.backend_self_test_passed and (.device_access | not)' >/dev/null
"$native" --json microphone processing verify |
    jq -e '.runnable and .processed_frames == 48000 and .input == "synthetic_memory_only"' >/dev/null
"$native" --json actions | jq -S . > "$work/native-catalog.json"
legacy_cli --json actions | jq -S . > "$work/legacy-catalog.json"
jq -e '[.actions[] | select(.id == "charge.thresholds")] | length == 1' "$work/native-catalog.json" >/dev/null
jq -S 'del(.actions[] | select(.id == "charge.thresholds" or .id == "charge.night" or
    .id == "charge.night-schedule" or .id == "charge.night-status" or
    .id == "display.plan-rgb8" or .id == "display.plan-rgb10" or .id == "desktop.rotation-tablet"))' "$work/native-catalog.json" > "$work/native-legacy-catalog.json"
cmp "$work/native-legacy-catalog.json" "$work/legacy-catalog.json"
"$native" --json actions plan desktop.rotation-tablet |
    jq -e '.argv == ["/usr/bin/uke-control", "desktop", "rotation", "tablet"] and
        .access == "user" and .confirmation_required and (.executed == false)' >/dev/null

for depth in 8 10; do
    id=display.plan-rgb$depth
    "$native" --json actions describe "$id" |
        jq -e '.access == "user" and .effect == "read" and (.confirmation_required == false)' >/dev/null
    "$native" --json actions plan "$id" |
        jq -e --arg depth "$depth" '.argv == ["/usr/bin/uke-control", "--json", "display", "plan", $depth] and
            .access == "user" and .effect == "read" and (.confirmation_required == false) and
            (.executed == false)' >/dev/null
done

"$native" --json actions plan charge.thresholds start=69 end=81 |
    jq -e '.argv == ["/usr/bin/uke-control", "charge", "thresholds", "69", "81"] and
        .access == "root" and .confirmation_required and (.executed == false)' >/dev/null
status=0
"$native" --json actions plan charge.thresholds start=81 end=69 > "$work/invalid-plan" 2> "$work/invalid-error" || status=$?
[[ $status == 64 && ! -s $work/invalid-plan ]]
printf 'PASS: installed AArch64 CLI reviews both charging thresholds and refuses an inverted pair\n'

"$native" --json actions describe charge.night-schedule |
    jq -e '.access == "root" and .effect == "device" and .confirmation_required and
        .inspect_action == "charge.night-status"' >/dev/null
"$native" --json actions plan charge.night-schedule mode=on wake=06:45 |
    jq -e '.argv == ["/usr/bin/uke-control", "charge", "night-schedule", "on", "06:45"] and
        .access == "root" and .confirmation_required and (.executed == false)' >/dev/null
"$native" --json actions plan charge.night-status |
    jq -e '.argv == ["/usr/bin/uke-control", "--json", "charge", "night-status"] and
        .access == "user" and .effect == "read" and (.confirmation_required == false) and
        (.executed == false)' >/dev/null
status=0
"$native" --json actions plan charge.night-schedule mode=on wake=24:00 \
    > "$work/invalid-plan" 2> "$work/invalid-error" || status=$?
[[ $status == 64 && ! -s $work/invalid-plan ]]
printf 'PASS: installed AArch64 CLI reviews the overnight schedule and rejects an invalid wake time\n'

while IFS= read -r id; do
    jq -r --arg id "$id" '
        def sample:
            if .default != "" or .optional then .default
            elif .kind == "path" then "fixture"
            elif .kind == "absolute_path" then "/tmp/fixture"
            elif .kind == "identifier" then "fixture"
            elif .kind == "interface" then "eth0"
            elif .kind == "usb_device" then "1-2"
            elif .kind == "input_device" then "/dev/input/event0"
            elif .kind == "partition_uuid" then "0123-abcd"
            elif .kind == "rgb_hex" then "#123abc"
            elif .kind == "swap_size" then "512"
            elif .kind == "repository" then "owner/repo"
            elif .kind == "integer" then (.minimum | tostring)
            elif .kind == "choice" then .choices[0].value
            else error("Unknown action parameter kind")
            end;
        .actions[] | select(.id == $id) | .parameters[] | .id + "=" + sample
    ' "$work/legacy-catalog.json" > "$work/arguments"
    mapfile -t args < "$work/arguments"
    "$native" --json actions describe "$id" | jq -S . > "$work/native-descriptor"
    legacy_cli --json actions describe "$id" | jq -S . > "$work/legacy-descriptor"
    cmp "$work/native-descriptor" "$work/legacy-descriptor"
    "$native" --json actions plan "$id" "${args[@]}" | jq -S . > "$work/native-plan"
    legacy_cli --json actions plan "$id" "${args[@]}" | jq -S . > "$work/legacy-plan"
    cmp "$work/native-plan" "$work/legacy-plan"
done < <(jq -r '.actions[].id' "$work/legacy-catalog.json")

printf 'PASS: installed AArch64 Rust CLI matches all %s existing descriptors and reviewed plans\n' \
    "$(jq '.actions | length' "$work/legacy-catalog.json")"
