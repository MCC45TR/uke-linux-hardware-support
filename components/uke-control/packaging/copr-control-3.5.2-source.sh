#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C
umask 077
if [[ $# != 2 ]]; then
    printf 'Usage: %s CONTROL_3.5.1_SUBMITTED_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi
component=$(realpath -e -- "$(dirname -- "$0")/..")
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]
source_hash=847c2c9899b2aef05ff399428d3d52dff1aff35c4d6c9b60c38f6b157ec9e9d6
prior=bfd1b3ff69db21ddb6c665bfb4b435694e53804e50ca20ae7e001bda3349fd7d
printf '%s  %s\n' "$source_hash" "$parent" | sha256sum --strict -c -
work=$(mktemp -d)
trap 'find "$work" -depth -delete' EXIT
mkdir "$work/"{SOURCES,SPECS,SRPMS,archive}
rpm2cpio "$parent" | (cd "$work/SOURCES"; cpio -id --quiet --no-absolute-filenames --no-preserve-owner)
archive="$work/SOURCES/ukectl-rust-startup.tar.xz"
spec="$work/SPECS/uke-control.spec"
mv "$work/SOURCES/uke-control.spec" "$spec"
printf '%s  %s\n' "$prior" "$archive" | sha256sum --strict -c -
tar -xJf "$archive" -C "$work/archive"
native="$work/archive/ukectl"
for module in drm_abi display_cadence adreno_stats; do
    test ! -e "$native/src/$module.rs"
    install -m644 "$component/ukectl/src/$module.rs" "$native/src/"
done
cargo="$native/Cargo.toml"
[[ $(grep -Fxc 'version = "3.5.1"' "$cargo") == 1 ]]
sed -i 's/^version = "3\.5\.1"$/version = "3.5.2"/' "$cargo"
while read -r module; do
    if [[ ! -s $native/src/$module.rs && ! -s $native/src/$module/mod.rs ]]; then
        printf 'Missing archived Rust module %s\n' "$module" >&2
        exit 1
    fi
done < <(sed -nE 's/^(pub(\([^)]*\))? )?mod ([A-Za-z_][A-Za-z0-9_]*);$/\3/p' "$native/src/lib.rs")
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" -C "$work/archive" ukectl
read -r hash _ < <(sha256sum "$archive")
awk -v prior="$prior" -v hash="$hash" '
    /^%global uke_control_version 3[.]5[.]1$/ {
        print "%global uke_control_version 3.5.2"
        version++; next
    }
    $1=="echo" && $2==prior && $3=="\"%{SOURCE144}\"" {
        print "echo " hash " \"%{SOURCE144}\" | sha256sum -c --strict"
        sources++; next
    }
    /^%changelog$/ {
        print
        print "* Wed Dec 02 2026 Uke Linux Maintainers - 3.5.2-1"
        print "- Include omitted DRM ABI, display cadence and Adreno statistics modules."
        print ""
        changes++; next
    }
    {print}
    END {if (version!=1 || sources!=1 || changes!=1) exit 1}
' "$spec" > "$spec.new"
mv "$spec.new" "$spec"
(cd "$work"; rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
    --define 'use_source_date_epoch_as_buildtime 1' --define '_topdir .' SPECS/uke-control.spec)
cp --no-clobber -- "$work/SRPMS/uke-control-3.5.2-1.fc46.src.rpm" "$output"
