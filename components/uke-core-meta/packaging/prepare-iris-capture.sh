#!/usr/bin/bash
# SPDX-License-Identifier: MIT
# Rebuild the existing Core Meta producer from its signed Dev parent.
set -Eeuo pipefail
export LC_ALL=C TZ=UTC SOURCE_DATE_EPOCH=1798382400
base=$(realpath -e "${1:?Core Meta 1.13.0 signed source RPM required}")
dest=$(realpath -m "${2:?output directory required}")
keydb=()
if [[ -n ${3:-} ]]; then keydb=(--dbpath "$(realpath -e "$3")"); fi
here=$(dirname "$(realpath "$0")")
video=$here/../../uke-video
echo "bc5ee18f996324255f1479377184ab26e350b6f9b255fe98da7d1ab46b3bf0c1  $base" | sha256sum -c --strict
rpmkeys "${keydb[@]}" --checksig "$base"
top=$(mktemp -d)
trap 'find "$top" -xdev -depth -delete' EXIT
mkdir "$top"/{SOURCES,SPECS,SRPMS}
cd "$top/SOURCES"
# cpio may finish at the trailer before rpm2cpio writes its final padding.
# Check each tool independently, retaining the producer's exit status.
rpm2cpio "$base" > "$top/parent.cpio"
cpio -idm --quiet --no-absolute-filenames --no-preserve-owner < "$top/parent.cpio"
mv uke-core-meta.spec ../SPECS/
install -m644 "$video/patches/0018-iris-uhd-capture.patch" "$video/src/iris-direct.hpp" \
    "$video/tests/iris-direct.cpp" "$video/tests/iris-capture.cpp" .
cd ../SPECS
patch --batch --forward --fuzz=0 -p1 < "$here/iris-capture.patch"
cd ..
touch -d "@$SOURCE_DATE_EPOCH" SOURCES/* SPECS/*.spec
rpmbuild -bs --target aarch64 --define '_topdir .' --define 'dist .fc46' \
    --define '_buildhost uke-copr-source' --define 'use_source_date_epoch_as_buildtime 1' \
    --define 'source_date_epoch_from_changelog 0' SPECS/uke-core-meta.spec
mkdir -p "$dest"
rpm=uke-core-meta-1.14.0-1.fc46.src.rpm
[[ ! -L $dest/$rpm ]]
if [[ ! -e $dest/$rpm ]]; then cp -n "SRPMS/$rpm" "$dest/$rpm"; fi
cmp "SRPMS/$rpm" "$dest/$rpm"
sha256sum "$dest/$rpm"
