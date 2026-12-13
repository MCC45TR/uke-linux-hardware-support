#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 2 ]]; then
    printf 'Usage: %s CONTROL_3.17.1_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

component=$(realpath -e "$(dirname -- "$0")/..")
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]
parent_hash=69f02fc2b3c94b02f20a6ddc2b8403bee2e8a36845aa4076b14831b888454f4e
rust_hash=86546e165b042a7ff9ebb6630d2b1750df2e5c9ed3a9e3acf7dfb796238b8866
epoch=1796255343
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

for change in 1f3e8f3f; do
    git -C "$component" show --format= --unified=1 "$change" -- ':(top)components/uke-control/ukectl' |
        (cd "$work/archive"; git apply -p3)
done
manifest=$work/archive/ukectl/Cargo.toml
[[ $(grep -Fxc 'version = "3.17.1"' "$manifest") == 1 ]]
sed -i 's/^version = "3[.]17[.]1"$/version = "3.17.2"/' "$manifest"
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" \
    -C "$work/archive" ukectl
read -r updated_hash _ < <(sha256sum "$archive")

awk -v prior="$rust_hash" -v current="$updated_hash" '
    $1 == "%global" && $2 == "uke_control_version" && $3 == "3.17.1" {
        print "%global uke_control_version 3.17.2"; version++; next
    }
    $1 == "echo" && $2 == prior && $3 == "\"%{SOURCE144}\"" {
        print "echo " current " \"%{SOURCE144}\" | sha256sum -c --strict"
        source_rust++; next
    }
    /^\* Thu Dec 03 2026 Uke Linux Maintainers - 3[.]17[.]1-1$/ {
        print "* Thu Dec 03 2026 Uke Linux Maintainers - 3.17.2-1"
        print "- Preserve the rollback interpreter through Fedora build postprocessing."
        print "- Keep PipeWire capture and playback format negotiation independent."
        print ""; changelog++
    }
    { print }
    END { if (version!=1 || source_rust!=1 || changelog!=1) exit 1 }
' "$spec" > "$spec.tmp"
mv -- "$spec.tmp" "$spec"
install -m644 "$component/src/uke-userspace-rollback" "$work/SOURCES/uke-userspace-rollback"
touch --date="@$epoch" "$spec" "$archive" "$work/SOURCES/uke-userspace-rollback"

(
    cd "$work"
    rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
        --define 'use_source_date_epoch_as_buildtime 1' --define '_topdir .' SPECS/uke-control.spec
)
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.17.2-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
