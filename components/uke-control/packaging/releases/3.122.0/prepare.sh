#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail
here=$(realpath "$(dirname "$0")")
parent=$(realpath -e "${1:?Control 3.121.0 source RPM required}")
top=$(realpath -m "${2:?new staging directory required}")
printf '%s  %s\n' 00ba238ff56c5d78a2aa441bfb54fcda9a38bca38dee825e9aa837c4117ef594 "$parent" | sha256sum --check --strict
mkdir -m700 "$top"
mkdir "$top"/{SOURCES,SPECS}
cd "$top"
rpm2cpio "$parent" | (cd SOURCES && cpio -idm --quiet --no-absolute-filenames)
mv SOURCES/uke-control.spec SPECS/
(cd SPECS && git apply --whitespace=error "$here/packaging.patch")
install -m644 "$here/microphone-echo.patch" SOURCES/
install -m644 "$here/uke-microphone.lua" "$here/check-microphone-default.sh" SOURCES/
rpmspec --target aarch64 -P SPECS/uke-control.spec >/dev/null
