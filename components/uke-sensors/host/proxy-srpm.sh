#!/usr/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Rebuild the existing, folded sensor proxy SRPM, including its retained SSC SDK.
set -euo pipefail
cd "$(dirname "$(realpath "$0")")/.."
dest=$(realpath -m "${1:?output directory required}")
srpm=referances/uke-iio-sensor-proxy-3.9-33.fc46.src.rpm
patch=0006-native-heading-single-lease.patch
sha256sum --check --strict packaging/iio-sensor-proxy/retained.sha256
top=$(mktemp -d)
trap 'rm -rf -- "$top"' EXIT
mkdir -p "$top"/{SPECS,SOURCES,SRPMS} "$dest"
rpm2cpio "$srpm" | (cd "$top/SOURCES" && cpio -idm --quiet --no-absolute-filenames --no-preserve-owner)
spec=uke-iio-sensor-proxy.spec
mv "$top/SOURCES/$spec" "$top/SPECS/"
cp "patches/iio-sensor-proxy/$patch" "$top/SOURCES/"
rpmbuild -bs --nodeps --target aarch64 --define "_topdir $top" "$top/SPECS/$spec"
install -m644 "$top/SRPMS/"*.src.rpm "$dest/"
