#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail
here=$(realpath "$(dirname "$0")")
parent=$(realpath -e "${1:?Signed Control 3.124.2 source RPM required}")
top=$(realpath -m "${2:?New staging directory required}")
printf '%s  %s\n' b83891294681b4cbe7eae1af18e92c288a53b6c793298a92762366a5dda856fa "$parent" | sha256sum --check --strict
mkdir -m700 "$top"
mkdir "$top"/{SOURCES,SPECS}
cd "$top"
rpm2cpio "$parent" | (cd SOURCES && cpio -idm --quiet --no-absolute-filenames --no-preserve-owner)
mv SOURCES/uke-control.spec SPECS/
(cd SPECS && git apply --whitespace=error "$here/packaging.patch")
install -m644 "$here/ssc-sar.rules" "$here/hevc-command-receiver.patch" SOURCES/
rpmspec --target aarch64 -P SPECS/uke-control.spec >/dev/null
