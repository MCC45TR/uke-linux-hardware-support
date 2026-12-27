#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail
here=$(realpath "$(dirname "$0")")
parent=$(realpath -e "${1:?Control 3.122.0 source RPM required}")
top=$(realpath -m "${2:?new staging directory required}")
printf '%s  %s\n' 882f741a859b7437f1d199c9d7bfe172ae3fe961d52c8258a8fbc75ed8ffdc4f "$parent" | sha256sum --check --strict
mkdir -m700 "$top"
mkdir "$top"/{SOURCES,SPECS}
cd "$top"
rpm2cpio "$parent" | (cd SOURCES && cpio -idm --quiet --no-absolute-filenames)
mv SOURCES/uke-control.spec SPECS/
(cd SPECS && git apply --whitespace=error "$here/packaging.patch")
install -m644 "$here/echo-cli.patch" SOURCES/
rpmspec --target aarch64 -P SPECS/uke-control.spec >/dev/null
