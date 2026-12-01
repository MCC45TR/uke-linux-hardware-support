#!/usr/bin/bash
set -Eeuo pipefail
export LC_ALL=C
umask 077

if [[ $# != 2 ]]; then
    printf 'Usage: %s FIRMWARE-18-SRPM NEW-INPUT-DIRECTORY\n' "$0" >&2
    exit 2
fi
assets=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output ]]

# Signed source artifact from the published Rawhide result of COPR 11339021.
printf '%s  %s\n' ed150a50b7cfc80de2fbbde8298bfe933414fbb1fa9ec172001b2f2533df98a7 "$parent" |
    sha256sum --check --strict
rpm2cpio "$parent" | cpio -t --quiet |
    awk '{ sub(/^\.\//,""); if ($0 !~ /^[A-Za-z0-9_.+-]+$/ || seen[$0]++) exit 1 }
         END { if (NR != 13) exit 1 }'

mkdir -- "$output"
(
    cd -- "$output"
    rpm2cpio "$parent" | cpio -idm --quiet --no-absolute-filenames --no-preserve-owner
    patch --batch --forward --fuzz=0 -p1 < "$assets/firmware-18-to-19.patch"
    install -m644 "$assets/uke-iris-firmware-compat.conf" .
)
[[ $(rpmspec --target aarch64 --define 'dist .fc46' -q --srpm \
    --qf '%{NAME}-%{VERSION}-%{RELEASE}' "$output/uke-firmware.spec") == uke-firmware-3.0.304.0-19.fc46 ]]
