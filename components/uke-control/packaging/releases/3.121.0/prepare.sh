#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail
here=$(realpath "$(dirname "$0")")
parent=$(realpath -e "${1:?Control 3.120.0 source RPM required}")
top=$(realpath -m "${2:?new staging directory required}")
printf '%s  %s\n' 363c62e8c813553ea3984bfb38cb6144a98f90703d73bfa442c73cad2835f852 "$parent" | sha256sum --check --strict
mkdir -m700 "$top"
mkdir "$top"/{SOURCES,SPECS}
cd "$top"
rpm2cpio "$parent" | (cd SOURCES && cpio -idm --quiet --no-absolute-filenames)
mv SOURCES/uke-control.spec SPECS/
(cd SPECS && git apply --whitespace=error "$here/packaging.patch")
install -m644 "$here/screen-wake.patch" SOURCES/
rpmspec --target aarch64 -P SPECS/uke-control.spec >/dev/null
