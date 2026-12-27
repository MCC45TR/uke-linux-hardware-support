#!/usr/bin/bash
# SPDX-License-Identifier: MIT
# Desktop only. Pass the matching native libc rlib as the first argument.
# No existing ADB server, physical USB device, home directory or network is used.
set -euo pipefail
umask 077
libc=$(realpath -e "${1:?Expected a native libc rlib}")
cd "$(dirname "$0")/.."
temp=$(mktemp -d)
trap 'rm -rf -- "$temp"' EXIT
cp ukectl/src/bin/uke-usb-session/{adb,adb_shell,adb_isolation,reverse}.rs tests/usb-adb-host.rs "$temp"
cd "$temp"
mkdir share
rustc --edition=2021 --test usb-adb-host.rs --extern libc="$libc" -o client
timeout 25s bwrap --unshare-all --die-with-parent --clearenv \
    --ro-bind /usr /usr --symlink usr/lib64 /lib64 --symlink usr/bin /bin \
    --ro-bind /etc /etc --dev /dev --proc /proc --tmpfs /sys --tmpfs /tmp \
    --setenv HOME /tmp --setenv PATH /usr/bin --setenv SHELL /bin/sh \
    --setenv ADB_SERVER_SOCKET localfilesystem:/tmp/usb-test-server \
    --bind "$temp" /data --chdir /data /usr/bin/bash -ec \
    'adb start-server; ./client handshake:: --nocapture' |& tee result
grep -Fq 'PASS adb client USB transport simulation' result
