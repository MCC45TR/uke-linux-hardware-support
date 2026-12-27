#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail
here=$(realpath "$(dirname "$0")")
parent=$(realpath -e "${1:?Signed Control 3.125.1 source RPM required}")
top=$(realpath -m "${2:?New staging directory required}")
printf '%s  %s\n' 6ac15b22091dc35da3368ac1dcfc51d22642d46797de7019f0d261b41b983a2e "$parent" | sha256sum --check --strict
mkdir -m700 "$top"
mkdir "$top"/{SOURCES,SPECS}
cd "$top"
rpm2cpio "$parent" | (cd SOURCES && cpio -idm --quiet --no-absolute-filenames --no-preserve-owner)
mv SOURCES/uke-control.spec SPECS/
(cd SPECS && git apply --whitespace=error "$here/packaging.patch")
install -m644 "$here/adb-in.patch" SOURCES/
rpmspec --target aarch64 -P SPECS/uke-control.spec >/dev/null
