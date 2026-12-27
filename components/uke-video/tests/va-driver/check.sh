#!/usr/bin/bash
# SPDX-License-Identifier: MIT
# PC only. Run on a locally built or independently verified driver for this CPU.
set -euo pipefail
umask 077
ulimit -c 0
here=$(dirname "$(realpath "$0")")
so=$(realpath -e "${1:?path to the trusted VA driver library}")
mode=${2:-current}
count=${3:-480}
tests=(encode decode surface)
unset UKE_TEST_CODED_CAPTURE
if [[ $mode == packets ]]; then
    export UKE_TEST_CODED_CAPTURE=1
    mode=ordered
fi
if [[ $mode == ordered ]]; then
    mode=current
    tests+=(ordered)
fi
[[ $mode == current || $mode == legacy ]]
[[ $count =~ ^[1-9][0-9]{0,3}$ && $count -ge 3 && $count -le 1920 ]]
work=$(mktemp -d)
trap 'find "$work" -xdev -depth -delete' EXIT
unset IRIS_VAAPI_DUMP IRIS_VAAPI_DEBUG IRIS_VAAPI_COPY
flags=$(pkg-config --cflags libva libdrm)
read -r -a headers <<< "$flags"
for test in "${tests[@]}"; do
    "${CXX:-g++}" -std=c++17 -O2 -Wall -Wextra -Werror -rdynamic -fno-operator-names \
        "${headers[@]}" "$here/$test.cpp" -ldl -o "$work/$test"
    timeout 90 "$work/$test" "$so" "$mode" "$count"
done
