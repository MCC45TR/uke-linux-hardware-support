#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail

[[ $# == 1 && $(uname -m) == aarch64 && $(id -u) != 0 ]]
root=$(realpath -- "$1")
units=$root/usr/lib/systemd/system
helper=$root/usr/libexec/uke-control/ukectl
test -x "$helper"
readelf -h "$helper" | grep -F AArch64
linkage=$(readelf -d "$helper")
for library in libext2fs libmount libselinux; do
    grep -Fq "$library.so." <<< "$linkage"
done
if grep -Eq 'libuke-control|libstdc[+][+]|libQt|libgtk' <<< "$linkage"; then
    printf 'The Rust startup binary links against the previous application runtime\n' >&2
    exit 1
fi
test "$(readlink "$units/ukectl.service")" = uke-control.service
test "$(systemctl --root="$root" is-enabled ukectl.service)" = alias
grep -Fxq 'Type=oneshot' "$units/uke-control.service"
grep -Fxq 'ExecStart=/usr/libexec/uke-control/ukectl' "$units/uke-control.service"

status=0
output=$("$helper" --invalid 2>&1) || status=$?
test "$status" = 64
test "$output" = 'uke-control: Usage: ukectl [verify-root-capacity]'

status=0
output=$("$helper" 2>&1) || status=$?
test "$status" = 1
test "$output" = 'uke-control: This setting requires root; use sudo uke-control'

printf 'PASS: AArch64 Rust helper owns the existing startup entry point and preserves refusal behavior\n'
