#!/usr/bin/bash
# SPDX-License-Identifier: GPL-2.0-only
set -Eeuo pipefail
test ! -e /etc/senemos/kernel-update.conf
old=$1
new=$2
shim=$3
work=$(mktemp -d)
trap 'find "$work" -depth -delete' EXIT

compare() {
    local old_status=0 new_status=0
    "$old" "$@" > "$work/old" 2>&1 || old_status=$?
    "$new" "$@" > "$work/new" 2>&1 || new_status=$?
    test "$old_status" = "$new_status"
    cmp "$work/old" "$work/new"
}
export LD_PRELOAD=$shim
export UKE_AUDIO_TEST_REQUIRE_LOCKED_READ=1
paths=(--acdb "$work/absent-acdb" --persist-directory "$work/absent-private")
for state in 0 1 2 3 4 5 6; do
    UKE_AUDIO_TEST_STATE=$state compare --ensure-loaded "${paths[@]}"
done
for fault in NOT_ROOT LOCK_FAILURE READ_FAILURE ABSENT USER_COMMAND USER_STATE NONVOLATILE READABLE_COMMAND WRITABLE_STATE BAD_ENUM REPLACED_AFTER_LOCK; do
    export "UKE_AUDIO_TEST_$fault=1"
    UKE_AUDIO_TEST_STATE=4 compare --ensure-loaded "${paths[@]}"
    unset "UKE_AUDIO_TEST_$fault"
done
for state in 1 5 6; do
    UKE_AUDIO_TEST_STATE=4 UKE_AUDIO_TEST_LOCKED_STATE=$state compare --ensure-loaded "${paths[@]}"
done
for operation in --check --load --ensure-loaded --status --has-control --gain-readiness; do
    UKE_AUDIO_TEST_STATE=4 compare --ensure-loaded "$operation" "${paths[@]}"
done
UKE_AUDIO_TEST_STATE=4 compare --load "${paths[@]}"
unset UKE_AUDIO_TEST_REQUIRE_LOCKED_READ
export UKE_AUDIO_TEST_REQUIRE_READONLY=1
for state in 0 1 2 3 4 5 6; do
    for operation in --status --has-control --gain-readiness; do
        UKE_AUDIO_TEST_STATE=$state compare "$operation" "${paths[@]}"
    done
done
unset LD_PRELOAD
printf '%s\n' 'Rust speaker runtime matches the published no-op, spoof/refusal and gain-223 CLI contracts with ALSA shims'
