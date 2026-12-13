#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 2 ]]; then
    printf 'Usage: %s CONTROL_3.7.1_PREPARED_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

component=$(realpath -e "$(dirname -- "$0")/..")
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]
parent_hash=4026621e6e08bd0193dfb58156f8933c1367c92a06d3be313979012d745297fa
rust_hash=f7647196b1aba1e0766bb8431df598ad72a197e2e34310784d8161e385ace2d9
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
native=$work/archive/ukectl
# Carry only the storage change onto the exact cumulative product input.
git -C "$component" show --format= --unified=1 4aa31dfb131ba12bcd7a5bb310101d72f8917a2f -- ':(top)components/uke-control/ukectl/src' |
    (cd "$work/archive"; git apply -p3)
test -s "$native/src/hardware/ufs.rs"
awk '$0 == "version = \"3.7.1\"" { sub(/3[.]7[.]1/, "3.8.0"); found++ }
     { print } END { if (found!=1) exit 1 }' "$native/Cargo.toml" > "$native/Cargo.toml.tmp"
mv -- "$native/Cargo.toml.tmp" "$native/Cargo.toml"
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" \
    -C "$work/archive" ukectl
read -r updated_hash _ < <(sha256sum "$archive")

awk -v prior="$rust_hash" -v current="$updated_hash" '
    /^%global uke_control_version 3[.]7[.]1$/ {
        print "%global uke_control_version 3.8.0"
        version++; next
    }
    $1 == "echo" && $2 == prior && $3 == "\"%{SOURCE144}\"" {
        print "echo " current " \"%{SOURCE144}\" | sha256sum -c --strict"
        source_rust++; next
    }
    /^cargo test --offline --target-dir target --lib display::plan:: -- --nocapture$/ {
        print
        print "cargo test --offline --target-dir target --lib hardware::ufs:: -- --nocapture"
        print "LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control hardware --help | grep -F \"hardware ufs-health\""
        native_test++; next
    }
    /^%changelog$/ {
        print
        print "* Wed Dec 02 2026 Uke Linux Maintainers - 3.8.0-1"
        print "- Report device and WriteBooster wear ranges and UFS link events in the local CLI and reports."
        print ""
        changelog++; next
    }
    { print }
    END { if (version!=1 || source_rust!=1 || native_test!=1 || changelog!=1) exit 1 }
' "$spec" > "$spec.tmp"
mv -- "$spec.tmp" "$spec"

(
    cd "$work"
    rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
        --define 'use_source_date_epoch_as_buildtime 1' --define '_topdir .' SPECS/uke-control.spec
)
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.8.0-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
