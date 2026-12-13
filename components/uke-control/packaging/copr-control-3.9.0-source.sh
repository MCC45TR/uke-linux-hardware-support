#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 2 ]]; then
    printf 'Usage: %s CONTROL_3.8.0_PREPARED_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

component=$(realpath -e "$(dirname -- "$0")/..")
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]
parent_hash=09dc1f2d7a4a7988f7f82780a3514a30a1a7ecc00e5c4b6cca43efa407341d49
rust_hash=76afd9fde62de53d7756a831722f63a9e0911e3a2e639ae865f1926c0bb099bb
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
# Carry only the private report change onto the exact cumulative product input.
git -C "$component" show --format= --unified=1 6076619d390d207ae5e36795be87bbcb37d0891e -- ':(top)components/uke-control/ukectl/src' |
    (cd "$work/archive"; git apply -p3)
grep -Fq 'display-kms.json' "$native/src/report.rs"
awk '$0 == "version = \"3.8.0\"" { sub(/3[.]8[.]0/, "3.9.0"); found++ }
     { print } END { if (found!=1) exit 1 }' "$native/Cargo.toml" > "$native/Cargo.toml.tmp"
mv -- "$native/Cargo.toml.tmp" "$native/Cargo.toml"
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" \
    -C "$work/archive" ukectl
read -r updated_hash _ < <(sha256sum "$archive")

awk -v prior="$rust_hash" -v current="$updated_hash" '
    /^%global uke_control_version 3[.]8[.]0$/ {
        print "%global uke_control_version 3.9.0"
        version++; next
    }
    $1 == "echo" && $2 == prior && $3 == "\"%{SOURCE144}\"" {
        print "echo " current " \"%{SOURCE144}\" | sha256sum -c --strict"
        source_rust++; next
    }
    /^cargo test --offline --target-dir target --lib hardware::ufs:: -- --nocapture$/ {
        print
        print "cargo test --offline --target-dir target --lib report:: -- --nocapture"
        native_test++; next
    }
    /^%changelog$/ {
        print
        print "* Wed Dec 02 2026 Uke Linux Maintainers - 3.9.0-1"
        print "- Include cached USB and DisplayPort topology and independent kernel collectors in the local report."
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
install -m644 "$work/SRPMS/uke-control-3.9.0-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
