#!/usr/bin/bash
# SPDX-License-Identifier: MIT
# Replay the existing Core Meta producer with the signed Dev inputs.
set -Eeuo pipefail
export LC_ALL=C TZ=UTC SOURCE_DATE_EPOCH=1798451520
base=$(realpath -e "${1:?Core Meta 1.15.3 signed source RPM required}")
dest=$(realpath -m "${2:?output directory required}")
keydb=()
if [[ -n ${3:-} ]]; then keydb=(--dbpath "$(realpath -e "$3")"); fi
here=$(dirname "$(realpath "$0")")
video=$here/../../uke-video
parent=afc45b6af41b865353106371e8f26662442a80f8ce0925c5db165f4659ca98c6
printf '%s  %s\n' "$parent" "$base" | sha256sum -c --strict
rpmkeys "${keydb[@]}" --checksig "$base"
top=$(mktemp -d)
trap 'find "$top" -xdev -depth -delete' EXIT
mkdir "$top"/{SOURCES,SPECS,SRPMS}
cd "$top/SOURCES"
rpm2cpio "$base" > "$top/parent.cpio"
cpio -idm --quiet --no-absolute-filenames --no-preserve-owner < "$top/parent.cpio"
mv uke-core-meta.spec ../SPECS/
install -m644 "$video/patches/0020-video-activity.patch" "$video/tests/activity-idle.cpp" .
cd ../SPECS
patch --batch --forward --fuzz=0 -p1 < "$here/video-activity.patch"
cd ..
touch -d "@$SOURCE_DATE_EPOCH" SOURCES/* SPECS/*.spec
rpmbuild -bs --target aarch64 --define '_topdir .' --define 'dist .fc46' \
    --define '_buildhost uke-copr-source' --define 'use_source_date_epoch_as_buildtime 1' \
    --define 'source_date_epoch_from_changelog 0' SPECS/uke-core-meta.spec
mkdir -p "$dest"
rpm=uke-core-meta-1.15.4-1.fc46.src.rpm
[[ ! -L $dest/$rpm ]]
if [[ ! -e $dest/$rpm ]]; then cp -n "SRPMS/$rpm" "$dest/$rpm"; fi
[[ -f $dest/$rpm && ! -L $dest/$rpm ]]
cmp "SRPMS/$rpm" "$dest/$rpm"
sha256sum "$dest/$rpm"
