#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail

if [[ $# != 4 || ! $3 =~ ^[0-9]+$ || ! $4 =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    printf 'Usage: %s CONTROL_SOURCE OUTPUT SOURCE_DATE_EPOCH CONTROL_VERSION\n' "$0" >&2
    exit 64
fi
source=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
stage=$(mktemp -d)
trap 'rm -r -- "$stage"' EXIT
mkdir -p "$stage/.control-sdk/src"
install -m644 "$source"/src/{client.cpp,client-catalog.cpp,client-process.cpp,client.hpp,frontend.hpp,sysfs.hpp} "$stage/.control-sdk/src/"
printf '%s\n' \
    '// SPDX-License-Identifier: MIT' '#pragma once' 'namespace uke {' \
    "inline constexpr const char* application_version=\"$4\";" '}' > "$stage/.control-sdk/src/version.hpp"
tar -C "$stage" --sort=name --mtime="@$3" --owner=0 --group=0 --numeric-owner -c .control-sdk | gzip -n > "$output"
