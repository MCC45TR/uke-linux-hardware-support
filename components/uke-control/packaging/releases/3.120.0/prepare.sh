#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail
here=$(realpath "$(dirname "$0")")
parent=$(realpath -e "${1:?Control 3.119.0 source RPM required}")
top=$(realpath -m "${2:?new staging directory required}")
printf '%s  %s\n' 2b74b29de0d767b20cd9bb7a8287cc913ba66fd56f9380b2c66a5b2c76acdfe5 "$parent" | sha256sum --check --strict
mkdir -m700 "$top"
mkdir "$top"/{SOURCES,SPECS}
cd "$top"
rpm2cpio "$parent" | (cd SOURCES && cpio -idm --quiet --no-absolute-filenames)
mv SOURCES/uke-control.spec SPECS/
(cd SPECS && git apply --whitespace=error "$here/packaging.patch")
install -m644 "$here/htp-label.patch" SOURCES/
rpmspec --target aarch64 -P SPECS/uke-control.spec >/dev/null
