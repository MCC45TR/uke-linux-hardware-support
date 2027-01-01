#!/usr/bin/bash
# SPDX-License-Identifier: MIT
# Transform the pinned submission for release 39 without modifying the other payloads.
set -euo pipefail
umask 077
export LC_ALL=C TZ=UTC SOURCE_DATE_EPOCH=1798790400
base=$(realpath -e "${1:?Source RPM for firmware release 39 required}")
dest=$(realpath -m "${2:?Output directory required}")
here=$(dirname "$(realpath "$0")")
digest=e28ecc28c2d38495eafc62e62b684a0f224e5e772192f407dc5779f6d6a04adb
printf '%s  %s\n' "$digest" "$base" | sha256sum -c --strict
rpmkeys --checksig --nosignature "$base"
top=$(mktemp -d)
trap 'find "$top" -xdev -depth -delete' EXIT
mkdir "$top"/{SOURCES,SPECS,SRPMS}
cd "$top/SOURCES"
rpm2cpio "$base" | cpio -idm --quiet --no-absolute-filenames --no-preserve-owner
spec=uke-firmware-303040.spec
mv "$spec" ../SPECS/
cd ../SPECS
patch --batch --forward --fuzz=0 -p1 < "$here/packaging.patch"
rpmspec --target aarch64 --define 'dist .fc46' -P "$spec" > "$top/expanded"
sed -n '/^%transfiletriggerin /,/^fi$/p' "$top/expanded" | tail -n +2 > "$top/trigger"
grep -Fq 'uke-cdsp-pogo-firmware --sync-installed || exit 1' "$top/trigger"
grep -Fq 'is-failed --quiet' "$top/trigger"
sh -n "$top/trigger"
cd ..
payload=uke-cdsp-pogo-runtime
tar -xf "SOURCES/$payload.tar.xz"
patch -d "$payload" --batch --forward --fuzz=0 -p1 < "$here/uke-cdsp-pogo-runtime.patch"
tar --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$SOURCE_DATE_EPOCH" \
    -cJf "SOURCES/$payload.tar.xz" "$payload"
touch -d "@$SOURCE_DATE_EPOCH" SOURCES/* SPECS/*.spec
rpmbuild -bs --target aarch64 --define '_topdir .' --define 'dist .fc46' \
    --define '_buildhost uke-copr-source' --define 'use_source_date_epoch_as_buildtime 1' \
    --define 'source_date_epoch_from_changelog 0' "SPECS/$spec"
mkdir -p "$dest"
rpm=uke-firmware-303040-3.0.304.0-40.fc46.src.rpm
[[ ! -L $dest/$rpm ]]
if [[ ! -e $dest/$rpm ]]; then cp -n "SRPMS/$rpm" "$dest/$rpm"; fi
[[ -f $dest/$rpm && ! -L $dest/$rpm ]]
cmp "SRPMS/$rpm" "$dest/$rpm"
sha256sum "$dest/$rpm"
