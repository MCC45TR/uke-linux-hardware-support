#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail
here=$(realpath "$(dirname "$0")")
component=$(realpath "$here/../../..")
parent=$(realpath -e "${1:?Control 3.118.0 source RPM required}")
top=$(realpath -m "${2:?new staging directory required}")
printf '%s  %s\n' 7931d60d5ff43f2eefa4d41a0dc5b5c5bb4483c9625bd29329c8274bc4f11316 "$parent" | sha256sum --check --strict
mkdir -m700 "$top"
mkdir "$top"/{SOURCES,SPECS}
cd "$top"
rpm2cpio "$parent" | (cd SOURCES && cpio -idm --quiet --no-absolute-filenames)
mv SOURCES/uke-control.spec SPECS/
(cd SPECS && git apply --whitespace=error "$here/packaging.patch")
install -m644 "$here/encryption-cli.patch" SOURCES/
install -m644 "$component/ukectl/src/test_commands/encryption.rs" SOURCES/test-encryption.rs
rpmspec --target aarch64 -P SPECS/uke-control.spec >/dev/null
