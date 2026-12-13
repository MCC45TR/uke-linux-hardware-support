#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail
export LC_ALL=C

if [[ $# -ne 2 ]]; then
    printf 'Usage: %s CONTROL_3.5.0_SUBMITTED_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi
component=$(realpath -e "$(dirname -- "$0")/..")
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]
parent_hash=3ac020d61344a6e350eb4e76144761a966e45144ed9006d3e593f83f96fc1e57
rust_hash=12b0de7916952ee88c249936900145b9eb2a890afdcfa4b5e60180e8bed39106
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
for path in Cargo.toml src/{drm_abi,adreno_stats,display_cadence,plymouth}.rs src/drm/offline.rs src/offline_charge/{entry,policy}.rs; do
    install -m644 "$component/ukectl/$path" "$work/archive/ukectl/$path"
done
while IFS= read -r module; do
    [[ -f $work/archive/ukectl/src/$module.rs || -f $work/archive/ukectl/src/$module/mod.rs ]]
done < <(sed -nE 's/^(pub )?mod ([a-z_0-9]+);$/\2/p' "$work/archive/ukectl/src/lib.rs")
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" \
    -C "$work/archive" ukectl
read -r updated_hash _ < <(sha256sum "$archive")
awk -v prior="$rust_hash" -v current="$updated_hash" '
    /^%global uke_control_version 3[.]5[.]0$/ {
        print "%global uke_control_version 3.5.1"
        version++; next
    }
    $1 == "echo" && $2 == prior && $3 == "\"%{SOURCE144}\"" {
        print "echo " current " \"%{SOURCE144}\" | sha256sum -c --strict"
        source_rust++; next
    }
    /^cargo test --offline --target-dir target --lib drm::offline:: -- --nocapture$/ {
        print
        print "cargo test --offline --target-dir target --lib plymouth:: -- --nocapture"
        native_test++; next
    }
    /^%changelog$/ {
        print
        print "* Wed Dec 02 2026 Uke Linux Maintainers - 3.5.1-1"
        print "- Present a complete first offline charging frame and report Plymouth handoff timing."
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
install -m644 "$work/SRPMS/uke-control-3.5.1-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
