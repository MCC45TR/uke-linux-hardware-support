#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail
here=$(realpath "$(dirname "$0")")
parent=$(realpath -e "${1:?Control 3.122.1 source RPM required}")
top=$(realpath -m "${2:?new staging directory required}")
printf '%s  %s\n' 80512a645eda10b02fe9041d9789182d3d2a72bd91e9fd9fd43d30b234fa7abc "$parent" | sha256sum --check --strict
mkdir -m700 "$top"
mkdir "$top"/{SOURCES,SPECS}
cd "$top"
rpm2cpio "$parent" | (cd SOURCES && cpio -idm --quiet --no-absolute-filenames)
mv SOURCES/uke-control.spec SPECS/
(cd SPECS && git apply --whitespace=error "$here/packaging.patch")
install -m644 "$here/monitor-quad.patch" SOURCES/
rpmspec --target aarch64 -P SPECS/uke-control.spec >/dev/null
