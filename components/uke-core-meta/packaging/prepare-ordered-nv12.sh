#!/usr/bin/bash
# SPDX-License-Identifier: MIT
# Extend the signed Core Meta 1.16.0 source from Dev build 11643126.
set -euo pipefail
export LC_ALL=C TZ=UTC SOURCE_DATE_EPOCH=1798794000
base=$(realpath -e "${1:?signed Core Meta 1.16.0 source RPM required}")
out=$(realpath -m "${2:?output directory required}")
keydb=()
if [[ -n ${3:-} ]]; then keydb=(--dbpath "$(realpath -e "$3")"); fi
here=$(dirname "$(realpath "$0")")
parent=ea7cd1340252bbfc208b2822459875a200bb30174ff2e9c461ab7e5784278415
printf '%s  %s\n' "$parent" "$base" | sha256sum -c --strict
rpmkeys "${keydb[@]}" --checksig "$base"
top=$(mktemp -d)
trap 'find "$top" -xdev -depth -delete' EXIT
mkdir "$top"/{SOURCES,SPECS,SRPMS}
cd "$top/SOURCES"
rpm2cpio "$base" | cpio -idm --quiet --no-absolute-filenames --no-preserve-owner
mv uke-core-meta.spec ../SPECS/
video=$here/../../uke-video
install -m644 "$video/patches/0023-ordered-nv12.patch" "$video/tests/iris-capture.cpp" .
cd ../SPECS
spec=uke-core-meta.spec
patch --batch --forward --fuzz=0 -p1 < "$here/ordered-nv12.patch"
rpmspec --target aarch64 --define 'dist .fc46' -P "$spec" > "$top/expanded"
test "$(grep -Fxc 'Version: 1.17.0' "$top/expanded")" = 3
grep -Fq './iris-capture-test --ordered-direct' "$top/expanded"
cd ..
touch -d "@$SOURCE_DATE_EPOCH" SOURCES/* SPECS/*.spec
rpmbuild -bs --target aarch64 --define '_topdir .' --define 'dist .fc46' \
    --define '_buildhost uke-copr-source' --define 'use_source_date_epoch_as_buildtime 1' \
    --define 'source_date_epoch_from_changelog 0' "SPECS/$spec"
mkdir -p "$out"
rpm=uke-core-meta-1.17.0-1.fc46.src.rpm
[[ ! -L $out/$rpm ]]
if [[ ! -e $out/$rpm ]]; then cp -n "SRPMS/$rpm" "$out/$rpm"; fi
[[ -f $out/$rpm && ! -L $out/$rpm ]]
cmp "SRPMS/$rpm" "$out/$rpm"
sha256sum "$out/$rpm"
