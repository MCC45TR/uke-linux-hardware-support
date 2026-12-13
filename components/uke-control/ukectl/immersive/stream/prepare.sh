#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail
test "$#" = 3
parent=$(realpath "$1")
sources=$(realpath "$2")
out=$(realpath -m "$3")
test "$out" != "$parent"
cd "$(dirname "$0")"
grep -Fxq '%global uke_control_version 3.76.1' "$parent"
if grep -q '^Source9916:' "$parent"; then exit 1; fi
archive=uke-control-stream-media.tar.xz
tar --sort=name --owner=0 --group=0 --mtime=@0 --mode=u+rwX,go+rX,go-w \
    -cJf "$sources/$archive" Cargo.toml gstukejoc.c src/lib.rs
digest=$(sha256sum "$sources/$archive" | cut -d' ' -f1)
awk -v archive="$archive" -v digest="$digest" -f stream.awk "$parent" > "$out"
