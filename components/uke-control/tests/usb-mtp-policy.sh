#!/usr/bin/bash
# SPDX-License-Identifier: MIT
# Desktop regression check. Pass the native cargo test executable for
# uke-usb-session built from the prepared package, with an active user bus.
set -euo pipefail
testbin=$(realpath -e "${1:?Expected the native uke-usb-session test executable}")
test -x "$testbin"
"$testbin" --list | grep -F 'mtp::tests::component_lookup: test'
systemd-run --user --wait --quiet --pipe --collect -p PrivateTmp=yes \
    -p RestrictSUIDSGID=yes -p NoNewPrivileges=yes -p LimitCORE=0 \
    "$testbin" --test-threads=1 mtp::
