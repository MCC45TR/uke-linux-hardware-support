#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail

[[ ! -e /etc/senemos/kernel-update.conf && $(uname -m) == aarch64 && $# == 1 ]]
upstream=$(realpath -e -- "$1")
mkdir -p build/mink
objects=()
for source in mink_adaptor.c supplicant.c syscall.S; do
    object=build/mink/$source.o
    "${CC:-gcc}" ${CFLAGS:-} -std=gnu11 -D_GNU_SOURCE -fPIC -pthread \
        -I"$upstream/libminkadaptor/include" -I"$upstream/libminkadaptor/src" \
        $(pkg-config --cflags qcomtee) -c "$upstream/libminkadaptor/src/$source" -o "$object"
    objects+=("$object")
done
"${AR:-ar}" crs build/mink/libuke_pogo_mink.a "${objects[@]}"
