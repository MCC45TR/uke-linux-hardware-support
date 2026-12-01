#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C
umask 077
[[ $# == 2 ]] || { echo 'Usage: compose-os4-stock-firmware.sh SIGNED-3.2.2-SRPM NEW-INPUT-DIRECTORY' >&2; exit 64; }
assets=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
parent=$(realpath -e -- "$1")
output=$(realpath -e -- "$(dirname -- "$2")")/$(basename -- "$2")
[[ ! -e $output && ! -L $output ]]
printf '%s  %s\n' 653de416d2fa3a32b8c6cf78426d6c714685c8ad46b70624bfc0bc4594ca3a11 "$parent" |
    sha256sum --check --strict
work=$(mktemp -d -- "$(dirname -- "$output")/.uke-control.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
(
    cd -- "$work"
    rpm2cpio "$parent" | cpio -idm --quiet --no-absolute-filenames --no-preserve-owner
    patch --batch --forward --fuzz=0 -p1 < "$assets/uke-control-os4-stock-firmware-spec.patch"
    install -m644 "$assets/uke-control-os4-stock-firmware.patch" .
)
[[ $(rpmspec --target aarch64 --define 'dist .fc46' -q --srpm --qf '%{NAME}-%{VERSION}-%{RELEASE}' "$work/uke-control.spec") == uke-control-3.3.0-1.fc46 ]]
mv -T --no-copy --update=none-fail -- "$work" "$output"
