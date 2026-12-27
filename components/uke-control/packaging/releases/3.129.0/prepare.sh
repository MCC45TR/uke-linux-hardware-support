#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail
export LC_ALL=C
here=$(realpath "$(dirname "$0")")
parent=$(realpath -e "${1:?Signed Control 3.128.0 source RPM required}")
top=$(realpath -m "${2:?New staging directory required}")
keys=${3:?Dev RPM key database required}
signature=$(rpmkeys --dbpath "$keys" -Kv "$parent")
grep -Fiq 'key fingerprint: 67f63efd4602a9fc1d506c9f323c18871901f98c: OK' <<<"$signature"
grep -Fq 'Payload SHA256 digest: OK' <<<"$signature"
[[ $(rpm --dbpath "$keys" -qp --qf '%{NAME}-%{VERSION}-%{RELEASE}-%{SOURCEPACKAGE}' "$parent") == uke-control-3.128.0-1.fc46-1 ]]
# Ignore signing time but bind every source name, size and SHA-256 digest.
inputs=$(rpm --dbpath "$keys" -qp --dump "$parent" | awk '{print $1,$2,$4}' | sort | sha256sum)
[[ ${inputs%% *} == 404e9f83e77792d22dfad961d5fdc8c955b7516c9f75b25e8d19b035a4fd9ed9 ]]
mkdir -m700 "$top"
mkdir "$top"/{SPECS,SOURCES}
cd "$top"
rpm2cpio "$parent" | (cd SOURCES && cpio -idm --quiet --no-absolute-filenames --no-preserve-owner)
mv SOURCES/uke-control.spec SPECS/
(cd SPECS && git apply --whitespace=error "$here/packaging.patch")
install -m644 "$here/adb-isolation.patch" SOURCES/
rpmspec --target aarch64 --define "_topdir $top" -P SPECS/uke-control.spec >/dev/null
