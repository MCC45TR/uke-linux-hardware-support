#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 2 ]]; then
    printf 'Usage: %s CONTROL_3.9.0_PREPARED_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

component=$(realpath -e "$(dirname -- "$0")/..")
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]
parent_hash=ac2b88b3298369990c20fff9039ee55d73ddd0959d148c24acd4fd68c71a8cba
rust_hash=677c52ca2e0bdbeb839d7ade5391e7454b3571e4bdf4e508fa2f645d0f39d630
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
tar -xJf "$archive" -C "$work/archive"
native=$work/archive/ukectl

# Apply just the selected leaf changes to the exact cumulative source member.
for change in 73473f3ddb71788138932178a8d0d84006e4cdf7 f9f7e681556f4f7d2027b3fbcc4e81c738824d30 c6d73568bd4f0a852cee2d44d48b579635db9edf; do
    git -C "$component" show --format= "$change" -- ':(top)components/uke-control/ukectl/src' |
        (cd "$work/archive"; git apply -p3)
done
awk '$0 == "version = \"3.9.0\"" { sub(/3[.]9[.]0/, "3.10.0"); found++ }
     { print } END { if (found!=1) exit 1 }' "$native/Cargo.toml" > "$native/Cargo.toml.tmp"
mv -- "$native/Cargo.toml.tmp" "$native/Cargo.toml"
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" \
    -C "$work/archive" ukectl
read -r updated_hash _ < <(sha256sum "$archive")

awk -v prior="$rust_hash" -v current="$updated_hash" '
    /^%global uke_control_version 3[.]9[.]0$/ {
        print "%global uke_control_version 3.10.0"
        version++; next
    }
    $1 == "echo" && $2 == prior && $3 == "\"%{SOURCE144}\"" {
        print "echo " current " \"%{SOURCE144}\" | sha256sum -c --strict"
        source_rust++; next
    }
    /^cargo test --offline --target-dir target --lib report:: -- --nocapture$/ {
        print
        print "cargo test --offline --target-dir target --lib offline_charge:: -- --nocapture"
        print "cargo test --offline --target-dir target --lib display:: -- --nocapture"
        native_test++; next
    }
    /^%changelog$/ {
        print
        print "* Thu Dec 03 2026 Uke Linux Maintainers - 3.10.0-1"
        print "- Use trained MST link data in the display planner."
        print "- Preserve the offline charging power-key deadline."
        print "- Report both USB pen barrel buttons."
        print ""
        changelog++; next
    }
    { print }
    END { if (version!=1 || source_rust!=1 || native_test!=1 || changelog!=1) exit 1 }
' "$spec" > "$spec.tmp"
mv -- "$spec.tmp" "$spec"
# The changelog date can be ahead of the builder's UTC day.
touch --date=@1796256000 "$spec" "$archive"

(
    cd "$work"
    rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
        --define 'use_source_date_epoch_as_buildtime 1' --define '_topdir .' SPECS/uke-control.spec
)
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.10.0-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
