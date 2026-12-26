#!/usr/bin/bash
# SPDX-License-Identifier: MIT
# Assemble the existing Control source workflow. This command never submits or
# installs a package. The second argument must be a new private staging directory.
set -euo pipefail
here=$(realpath "$(dirname "$0")")
component=$(realpath "$here/../../..")
parent=$(realpath -e "${1:?Uke Control 3.117.1 source RPM required}")
top=$(realpath -m "${2:?new staging directory required}")
printf '%s  %s\n' b6b332634599dab9ac95177c5487ee778282fed0bc299b69e7f79bc969d73fc8 "$parent" | sha256sum --check --strict
mkdir -m700 "$top"
mkdir "$top"/{SOURCES,SPECS}
cd "$top"
rpm2cpio "$parent" | (cd SOURCES && cpio -idm --quiet --no-absolute-filenames)
mv SOURCES/uke-control.spec SPECS/
(cd SPECS && git apply --whitespace=error "$here/packaging.patch")
install -m644 "$here/plymouth-events.patch" SOURCES/
tar --sort=name --owner=0 --group=0 --numeric-owner --mtime=@1798243200 -C "$component/ukectl" \
    -cJf SOURCES/plymouth-events.tar.xz src/restart.rs src/plymouth.rs src/plymouth/events.rs src/plymouth/thermal.rs packaging/plymouth
rpmspec --target aarch64 -P SPECS/uke-control.spec >/dev/null
