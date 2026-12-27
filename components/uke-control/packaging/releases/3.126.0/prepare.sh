#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail
here=$(realpath "$(dirname "$0")")
parent=$(realpath -e "${1:?Signed Control 3.125.2 source RPM required}")
top=$(realpath -m "${2:?New staging directory required}")
keys=${3:?Dev RPM key database required}
export LC_ALL=C
rpmkeys --dbpath "$keys" -Kv "$parent" |grep -Fi 'key fingerprint: 67f63efd4602a9fc1d506c9f323c18871901f98c: OK' >/dev/null
[[ $(rpm --dbpath "$keys" -qp --qf '%{NAME}-%{VERSION}-%{RELEASE}-%{SOURCEPACKAGE}' "$parent") == uke-control-3.125.2-1.fc46-1 ]]
[[ $(rpm --dbpath "$keys" -qp --dump "$parent" |awk '{print $1,$2,$4}'|sort|sha256sum|cut -c1-64) == fecff167fd657b429c56acaee93fcd31ec74fc0584a05c549717c1ea9ccf04a8 ]]
mkdir -m700 "$top"
mkdir "$top"/{SPECS,SOURCES}
cd "$top"
rpm2cpio "$parent" | (cd SOURCES && cpio -idm --quiet --no-absolute-filenames --no-preserve-owner)
mv SOURCES/uke-control.spec SPECS/
(cd SPECS && git apply --whitespace=error "$here/packaging.patch")
install -m644 "$here/projection.patch" SOURCES/
rpmspec --target aarch64 -P SPECS/uke-control.spec >/dev/null
