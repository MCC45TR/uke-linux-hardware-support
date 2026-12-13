#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 2 ]]; then
    printf 'Usage: %s CONTROL_3.16.0_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

component=$(realpath -e "$(dirname -- "$0")/..")
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]
parent_hash=d8a04688130aeab65979c6809c69d7f8b19568fce9744831f79c11f2e7a0a541
rust_hash=aa53b31362dbb191286def3f4a28826df0bc07bbdbe2dcad31cbd70c06b158d3
epoch=1796259600
printf '%s  %s\n' "$parent_hash" "$parent" | sha256sum -c --strict

work=$(mktemp -d)
packed=
cleanup() {
    find "$work" -xdev -depth -delete
    if [[ -n $packed ]]; then unlink -- "$packed"; fi
}
trap cleanup EXIT
mkdir -p "$work"/{SOURCES,SPECS,SRPMS,archive}
rpm2cpio "$parent" | (cd "$work/SOURCES"; cpio -idm --quiet --no-absolute-filenames)
archive=$work/SOURCES/ukectl-rust-startup.tar.xz
spec=$work/SPECS/uke-control.spec
mv -- "$work/SOURCES/uke-control.spec" "$spec"
printf '%s  %s\n' "$rust_hash" "$archive" | sha256sum -c --strict
tar -xmJf "$archive" -C "$work/archive"

for change in fe3cd22a b7416014 856e033c; do
    git -C "$component" show --format= --unified=1 "$change" -- ':(top)components/uke-control/ukectl' |
        (cd "$work/archive"; git apply -p3)
done
manifest=$work/archive/ukectl/Cargo.toml
[[ $(grep -Fxc 'version = "3.16.0"' "$manifest") == 1 ]]
sed -i 's/^version = "3[.]16[.]0"$/version = "3.17.0"/' "$manifest"
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" \
    -C "$work/archive" ukectl
read -r updated_hash _ < <(sha256sum "$archive")
install -m644 "$component/src/uke-userspace-rollback" "$work/SOURCES/uke-userspace-rollback"
touch --date="@$epoch" "$work/SOURCES/uke-userspace-rollback"

awk -v prior="$rust_hash" -v current="$updated_hash" '
    $1 == "%global" && $2 == "uke_control_version" && $3 == "3.16.0" {
        print "%global uke_control_version 3.17.0"; version++; next
    }
    $1 == "echo" && $2 == prior && $3 == "\"%{SOURCE144}\"" {
        print "echo " current " \"%{SOURCE144}\" | sha256sum -c --strict"
        source_rust++; next
    }
    /^\* Thu Dec 03 2026 Uke Linux Maintainers - 3[.]16[.]0-1$/ {
        print "* Thu Dec 03 2026 Uke Linux Maintainers - 3.17.0-1"
        print "- Expose the display mode planner as two read-only RGB depth actions."
        print "- Report physical pen dimensions from evdev to standard USB HID hosts."
        print "- Remove temporary RPM copies after verifying the staged rollback root."
        print ""; changelog++
    }
    { print }
    END { if (version!=1 || source_rust!=1 || changelog!=1) exit 1 }
' "$spec" > "$spec.tmp"
mv -- "$spec.tmp" "$spec"
touch --date="@$epoch" "$spec" "$archive"

(
    cd "$work"
    rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
        --define 'use_source_date_epoch_as_buildtime 1' --define '_topdir .' SPECS/uke-control.spec
)
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.17.0-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
