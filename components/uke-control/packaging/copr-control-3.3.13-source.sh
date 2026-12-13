#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 2 ]]; then
    printf 'Usage: %s CONTROL_3.3.12_SUBMITTED_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

component=$(realpath -e "$(dirname -- "$0")/..")
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]
parent_hash=105a83105f778a6da5c936718801df3ae77847e57f9cb3f1635f950e2b8f2263
rust_hash=6710d7b1b79ea3af9c85469c556d70c18649668be29e2fce3d1b2893d9776706
printf '%s  %s\n' "$parent_hash" "$parent" | sha256sum -c --strict

work=$(mktemp -d)
packed=
cleanup() {
    find "$work" -depth -delete
    if [[ -n $packed ]]; then unlink -- "$packed"; fi
}
trap cleanup EXIT
mkdir -p "$work"/{SOURCES,SPECS,SRPMS,archive}
rpm2cpio "$parent" | (cd "$work/SOURCES"; cpio -idm --quiet --no-absolute-filenames)
archive=$work/SOURCES/ukectl-rust-startup.tar.xz
spec=$work/SPECS/uke-control.spec
mv -- "$work/SOURCES/uke-control.spec" "$spec"
printf '%s  %s\n' "$rust_hash" "$archive" | sha256sum -c --strict
tar -xJf "$archive" -C "$work/archive"
install -m644 "$component/ukectl/src/kernel_update/"{entry,record}.rs \
    "$work/archive/ukectl/src/kernel_update/"
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" \
    -C "$work/archive" ukectl
read -r new_rust_hash _ < <(sha256sum "$archive")

awk -v prior="$rust_hash" -v digest="$new_rust_hash" '
    /^%global uke_control_version 3[.]3[.]12$/ {
        print "%global uke_control_version 3.3.13"
        version++; next
    }
    $1 == "echo" && $2 == prior && $3 == "\"%{SOURCE144}\"" {
        print "echo " digest " \"%{SOURCE144}\" | sha256sum -c --strict"
        source++; next
    }
    /^%changelog$/ {
        print
        print "* Wed Dec 02 2026 Uke Linux Maintainers - 3.3.13-1"
        print "- Verify a matching pending kernel trial without rewriting the inactive slot."
        print ""
        next
    }
    { print }
    END { if (version!=1 || source!=1) exit 1 }
' "$spec" > "$spec.tmp"
mv -- "$spec.tmp" "$spec"

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' --define "_topdir $work" "$spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.3.13-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
