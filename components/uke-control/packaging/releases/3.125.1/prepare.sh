#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail
here=$(realpath "$(dirname "$0")")
parent=$(realpath -e "${1:?Signed Control 3.125.0 source RPM required}")
top=$(realpath -m "${2:?New staging directory required}")
printf '%s  %s\n' 90f5b11ea64c6769ae995d1dd65208d69e37424723e1ca7b8d593cc73922a43e "$parent" | sha256sum --check --strict
mkdir -m700 "$top"
mkdir "$top"/{SOURCES,SPECS}
cd "$top"
rpm2cpio "$parent" | (cd SOURCES && cpio -idm --quiet --no-absolute-filenames --no-preserve-owner)
mv SOURCES/uke-control.spec SPECS/
(cd SPECS && git apply --whitespace=error "$here/packaging.patch")
install -m644 "$here/control-maintenance.patch" SOURCES/
rpmspec --target aarch64 -P SPECS/uke-control.spec >/dev/null
