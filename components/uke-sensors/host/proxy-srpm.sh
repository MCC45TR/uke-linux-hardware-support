#!/usr/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Rebuild the existing, folded sensor proxy SRPM, including its retained SSC SDK.
set -euo pipefail
cd "$(dirname "$(realpath "$0")")/.."
dest=$(realpath -m "${1:?output directory required}")
srpm=referances/uke-iio-sensor-proxy-3.9-33.fc46.src.rpm
sha256sum --check --strict packaging/iio-sensor-proxy/retained.sha256
top=$(mktemp -d)
staged=
trap 'rm -rf -- "$top"; if [[ -n $staged ]]; then rm -f -- "$staged"; fi' EXIT
mkdir -p "$top"/{SPECS,SOURCES,SRPMS} "$dest"
rpm2cpio "$srpm" | (cd "$top/SOURCES" && cpio -idm --quiet --no-absolute-filenames --no-preserve-owner)
spec=uke-iio-sensor-proxy.spec
mv "$top/SOURCES/$spec" "$top/SPECS/"
prev=0006-native-heading-single-lease.patch
cmp "patches/iio-sensor-proxy/$prev" "$top/SOURCES/$prev"
install -m644 patches/iio-sensor-proxy/0007-route-sensor-updates-to-subscribers.patch \
    patches/iio-sensor-proxy/0008-recover-from-ssc-startup-failures.patch \
    patches/libssc/0012-block-ssc-waits-and-release-client-references.patch "$top/SOURCES/"
for rev in 34 36; do
    patch -d "$top/SPECS" -p1 --fuzz=0 --no-backup-if-mismatch -f \
        <"packaging/iio-sensor-proxy/3.9-$rev.spec.patch"
done

# Keep the release independent of the checkout time, permissions and hostname.
export SOURCE_DATE_EPOCH=1798416000
chmod 0644 "$top"/{SOURCES,SPECS}/*
touch -d "@$SOURCE_DATE_EPOCH" "$top"/{SOURCES,SPECS}/*
(
    cd "$top"
    rpmbuild -bs --nodeps --target aarch64 --define '_topdir .' \
        --define '_buildhost uke-dev' --define 'source_date_epoch_from_changelog 0' \
        --define 'use_source_date_epoch_as_buildtime 1' "SPECS/$spec"
)
rpm=uke-iio-sensor-proxy-3.9-36.fc46.src.rpm
staged=$(mktemp "$dest/.proxy.XXXXXXXX")
install -m644 "$top/SRPMS/$rpm" "$staged"
if ! ln -T -- "$staged" "$dest/$rpm" 2>/dev/null; then
    [[ -f $dest/$rpm && ! -L $dest/$rpm ]]
    cmp "$staged" "$dest/$rpm"
fi
