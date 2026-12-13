#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail
test "$#" = 3
parent=$(realpath "$1")
sources=$(realpath "$2")
out=$(realpath -m "$3")
test "$out" != "$parent"
cd "$(dirname "$0")/../.."
grep -Fxq '%global uke_control_version 3.77.0' "$parent"
if grep -q '^Source9917:' "$parent"; then exit 1; fi
archive=uke-control-notification-light.tar.xz
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
cp ukectl/src/{bus,service_event,led_broker,led_notifications,led_pattern}.rs packaging/uke-control-notification-light.service "$stage"
sed -n '/^fn run(words: Vec<OsString>)/,+5p' ukectl/src/bin/ukectl-cli/main.rs | tail -n5 >"$stage/dispatch"
grep -Fq 'ukectl::led_notifications::command' "$stage/dispatch"
tar --sort=name --owner=0 --group=0 --mtime=@0 --mode=u+rwX,go+rX,go-w \
    -C "$stage" -cJf "$sources/$archive" .
digest=$(sha256sum "$sources/$archive" | cut -d' ' -f1)
awk -v archive="$archive" -v digest="$digest" -f packaging/notification-light/spec.awk "$parent" > "$out"
