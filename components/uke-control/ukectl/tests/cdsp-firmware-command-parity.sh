#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
test "$(id -u)" != 0
test ! -e /etc/senemos/kernel-update.conf
old=$1
new=$2
work=$(mktemp -d)
trap 'find "$work" -depth -delete' EXIT
compare() {
    local before=0 after=0
    "$old" "$@" > "$work/old" 2>&1 || before=$?
    "$new" "$@" > "$work/new" 2>&1 || after=$?
    test "$before" = 1
    test "$before" = "$after"
    cmp "$work/old" "$work/new"
}
compare
compare --help
compare --preflight
compare --preflight-auth
compare --inspect-stock
compare --sync-installed
compare --provision-idle-current
compare --prepare-target 7.3.6-35-unstable
compare --verify-target 7.3.5-38
compare --import foo
compare --import-auth 7.3.6-035-unstable
printf '%s\n' 'Rust CDSP firmware command matches the published argument and non-root refusal paths'
