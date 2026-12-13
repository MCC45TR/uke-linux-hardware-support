#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail

if [[ $# != 1 && $# != 2 ]]; then
    printf 'Usage: %s UKE_CONTROL_SOURCE_ROOT [OUTPUT_ROOT]\n' "$0" >&2
    exit 64
fi

source_root=$(realpath -e -- "$1")
output_root=$(realpath -e -- "${2:-$source_root}")
overlay=$(dirname -- "$(realpath -e -- "$0")")
expected_main=0f5a1464e047d38d8226c720892e047a47bef949b6177adb59a4004f9b7f355c
main="$source_root/src/main.cpp"
target="$output_root/src/ukectl-delegation.hpp"

printf '%s  %s\n' "$expected_main" "$main" | sha256sum --check --strict --quiet
options=(--forward --fuzz 0 --input "$overlay/main.cpp.patch")
if [[ $source_root != "$output_root" ]]; then
    options+=(--output "$output_root/src/main.cpp")
elif [[ -e $target || -L $target ]]; then
    printf 'Source already contains %s\n' "$target" >&2
    exit 1
fi
patch --dry-run "${options[@]}" "$main"
patch "${options[@]}" "$main"
install -m644 "$overlay/delegate.hpp" "$target"
