#!/usr/bin/bash
# SPDX-License-Identifier: MIT
# Assemble the existing Core Meta source family. No separate VA package.
set -Eeuo pipefail
base=$(realpath "${1:?signed Core Meta 1.3.1 source RPM required}")
output=$(realpath -m "${2:?new RPM output directory required}")
here=$(cd -- "$(dirname -- "$0")" && pwd)
video="$here/../../uke-video"
echo "db5811372bf7e8bc13d1d0a6ea38d7196129b30cc7054b2798bacc7b8077ed40  $base" | sha256sum -c --strict
mkdir "$output"
cd "$output"
mkdir SOURCES SPECS
cd SOURCES
rpm2cpio "$base" | cpio -idm --quiet --no-absolute-filenames --no-preserve-owner
mv uke-core-meta.spec ../SPECS/
install -m644 "$video/patches/0009-p010-uhd-transfer.patch" "$video/src/p010-transfer.hpp" \
    "$video/tests/p010-transfer.cpp" "$video/packaging/prepare-p010.sh" .
install -m644 "$video/patches/0010-vp9-direct-capture.patch" "$video/src/iris-direct.hpp" "$video/tests/iris-direct.cpp" .
install -m644 "$video/patches/0011-vp9-completion.patch" "$video/tests/decode-error-contract.sh" "$video/tests/vp9-slice.cpp" .
install -m644 "$video/patches/0012-vp9-nv12-capture.patch" .
install -m644 "$video/patches/0015-uhd-private-input.patch" "$video/tests/encoder-upload.cpp" "$video/src/encoder-input.hpp" "$video/tests/encoder-input.cpp" .
install -m644 "$video/src/uke-chrome-video" "$video/tests/chrome-launcher.sh" .
install -m644 "$video/patches/0016-accept-i420-surface-requests.patch" .
install -m644 "$here"/../../uke-desktop-metas/src/{plasma.json,kwinrc,uke-control.menu} .
install -m644 "$here"/../src/{uke-kernel-retention,uke-kernel-retention.service,60-uke-retention.conf} "$here"/../tests/kernel-retention.sh .
install -m644 "$here"/../../uke-desktop-metas/src/uke-keyboard.{sh,upd} "$here"/../tests/keyboard-upgrade.sh .
cd ../SPECS
patch --batch --forward --fuzz=0 -p1 < "$here/uhd-p010.patch"
cd ..
export LC_ALL=C TZ=UTC SOURCE_DATE_EPOCH=1797120000
touch -d "@$SOURCE_DATE_EPOCH" SOURCES/* SPECS/*.spec
rpmbuild -bs --target aarch64 --define "_topdir ." --define "_smp_build_ncpus 4" --define 'dist .fc46' \
    --define '_buildhost uke-copr-source' --define 'use_source_date_epoch_as_buildtime 1' \
    --define 'source_date_epoch_from_changelog 0' SPECS/uke-core-meta.spec
