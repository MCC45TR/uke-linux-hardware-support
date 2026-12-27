#!/usr/bin/bash
# SPDX-License-Identifier: MIT
# Update only the existing VA driver and its checks in the signed Dev source.
set -euo pipefail
export LC_ALL=C TZ=UTC SOURCE_DATE_EPOCH=1798372800
base=$(realpath -e "${1:?Core Meta 1.11.2 signed source RPM required}")
dest=$(realpath -m "${2:?output directory required}")
keydb=()
if [[ -n ${3:-} ]]; then keydb=(--dbpath "$(realpath -e "$3")"); fi
here=$(dirname "$(realpath "$0")")
video=$here/../../uke-video
echo "ee3911aaa1d95cbfde37143818b6af67533190e36ef2b18ef8874c6896e24b43  $base" | sha256sum -c --strict
rpmkeys "${keydb[@]}" --checksig "$base"
top=$(mktemp -d)
trap 'find "$top" -depth -delete' EXIT
mkdir "$top"/{SOURCES,SPECS,SRPMS}
cd "$top/SOURCES"
rpm2cpio "$base" | cpio -idm --quiet --no-absolute-filenames --no-preserve-owner
mv uke-core-meta.spec ../SPECS/
install -m644 "$video/patches/0017-iris-buffer-ownership.patch" "$video/src/encoder-input.hpp" \
    "$video/tests/vp9-slice.cpp" "$video/tests/iris-queues.cpp" .
cd ../SPECS
patch --batch --forward --fuzz=0 -p1 < "$here/iris.patch"
cd ..
touch -d "@$SOURCE_DATE_EPOCH" SOURCES/* SPECS/*.spec
rpmbuild -bs --target aarch64 --define '_topdir .' --define 'dist .fc46' \
    --define '_buildhost uke-copr-source' --define 'use_source_date_epoch_as_buildtime 1' \
    --define 'source_date_epoch_from_changelog 0' SPECS/uke-core-meta.spec
mkdir -p "$dest"
rpm=uke-core-meta-1.12.0-1.fc46.src.rpm
if [[ ! -e $dest/$rpm ]]; then cp -n "SRPMS/$rpm" "$dest/$rpm"; fi
cmp "SRPMS/$rpm" "$dest/$rpm"
sha256sum "$dest/$rpm"
