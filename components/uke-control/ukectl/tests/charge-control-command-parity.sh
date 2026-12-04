#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
cpp=$1
rust=$2
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
if [[ -e /sys/class/power_supply/qcom-battmgr-bat || -e /sys/class/power_supply/qcom-battmgr-usb ]]; then
    printf '%s\n' 'ARM64 command comparison requires a builder without Uke power supplies' >&2
    exit 1
fi
compare() {
    local old=0 new=0
    "$cpp" "$@" > "$work/old" || old=$?
    "$rust" "$@" > "$work/new" || new=$?
    test "$old" = "$new"
    if [[ $new == 69 ]]; then jq -e 'type == "object" and (.reason | type == "string")' "$work/new" >/dev/null; fi
    if ! cmp -s "$work/old" "$work/new"; then
        jq -S . "$work/old" > "$work/old-sorted"
        jq -S . "$work/new" > "$work/new-sorted"
        cmp "$work/old-sorted" "$work/new-sorted"
    fi
}
"$cpp" --help > "$work/legacy-help"
"$rust" --help > "$work/native-help"
night_line='uke-charge-control night on|off  (root; matching O82 firmware)'
watch_line='uke-charge-control night-watch  (root; power supply event service)'
for line in "$night_line" "$watch_line"; do
    test "$(grep -Fxc -- "$line" "$work/native-help")" = 1
done
grep -Fvx -e "$night_line" -e "$watch_line" -- "$work/native-help" > "$work/common-help"
cmp "$work/legacy-help" "$work/common-help"

native_refuses() {
    local reason=$1 status=0
    shift
    "$rust" "$@" > "$work/native-refusal" || status=$?
    test "$status" = 69
    jq -e --arg reason "$reason" '.reason == $reason and .applied == false and
        .write_delivery_may_be_uncertain == false' "$work/native-refusal" >/dev/null
}

native_refuses control_provider_unverified night on
native_refuses control_provider_unverified night off
native_refuses control_provider_unverified night-watch
native_refuses control_arguments_invalid night
native_refuses control_arguments_invalid night-watch unexpected

compare
for verb in capabilities status admission protocols settings protection protection-status protection-serve protocol-inspect \
    apply-cap80 apply-cap80-online enable-cap80 moisture-enable verify cap80 band80-90 threshold-off serve slow automatic profile-restore \
    unsupported; do
    compare "$verb"
done
compare pair
compare pair 70 80
compare identity-review /nonexistent
compare capabilities extra
printf '%s\n' 'Rust charge-control matches published CLI help, capabilities, errors and hardware absence exit statuses'
