#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail
export LC_ALL=C TZ=UTC SOURCE_DATE_EPOCH=1798315200
base=$(realpath -e "${1:?Core Meta 1.10.1 source RPM}")
dest=$(realpath -m "${2:?output directory}")
keydb=()
if [[ -n ${3:-} ]]; then keydb=(--dbpath "$(realpath -e "$3")"); fi
here=$(dirname "$(realpath "$0")")
echo "76281ab85758d5e1eb946a9b5d34e2087abb972d3f7e77688ec8a388f183fe0c  $base" | sha256sum -c --strict
rpmkeys "${keydb[@]}" --checksig "$base"
top=$(mktemp -d)
trap 'find "$top" -depth -delete' EXIT
mkdir "$top"/{SOURCES,SPECS,SRPMS}
cd "$top/SOURCES"
rpm2cpio "$base" | cpio -idm --quiet --no-absolute-filenames --no-preserve-owner
mv uke-core-meta.spec ../SPECS/
unlink uke-plymonth-1.3.1.tar.xz
make -C "$here/../../uke-desktop-packaging" theme-sources outdir="$top/SOURCES"
read -r digest _ < <(sha256sum uke-plymonth-1.3.2.tar.xz)
cd ../SPECS
patch --batch --forward --fuzz=0 -p1 < "$here/splash.patch"
sed -i "s/@SPLASH_SHA256@/$digest/" uke-core-meta.spec
grep -Fx "echo $digest %{SOURCE1} | sha256sum -c --strict" uke-core-meta.spec
cd ..
touch -d "@$SOURCE_DATE_EPOCH" SOURCES/* SPECS/*.spec
rpmbuild -bs --target aarch64 --define '_topdir .' --define 'dist .fc46' \
    --define '_buildhost uke-copr-source' --define 'use_source_date_epoch_as_buildtime 1' \
    --define 'source_date_epoch_from_changelog 0' SPECS/uke-core-meta.spec
mkdir -p "$dest"
rpm=uke-core-meta-1.10.2-1.fc46.src.rpm
if [[ -e "$dest/$rpm" ]]; then cmp "SRPMS/$rpm" "$dest/$rpm"; else cp -n "SRPMS/$rpm" "$dest/$rpm"; fi
cmp "SRPMS/$rpm" "$dest/$rpm"
sha256sum "$dest/$rpm"
