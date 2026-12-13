#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 2 ]]; then
    printf 'Usage: %s CONTROL_3.6.0_PREPARED_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi
assets=$(realpath -e "$(dirname -- "$0")")
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]
parent_hash=f91e00cf9d645e7a521ae762ed5e1b1c0cf68418a0741f49ccbf53038362ea1e
rust_hash=228f2088ac7dbb7d8cf056b2dbbe2be29ac4eee1cadfb2bb34085261c590d9a1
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
(
    cd "$work/archive"
    git apply --check --whitespace=error "$assets/manual-pair-native.patch"
    git apply --whitespace=error "$assets/manual-pair-native.patch"
    for input in ukectl/Cargo.toml ukectl/tools/{fastrpc-integration,speaker-runtime}/Cargo.toml; do
        test "$(grep -Ec '^version = "3\.(5\.2|6\.0)"$' "$input")" = 1
        sed -Ei 's/^version = "3\.(5\.2|6\.0)"$/version = "3.7.0"/' "$input"
        grep -Fxq 'version = "3.7.0"' "$input"
    done
)
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" -C "$work/archive" ukectl
read -r updated_hash _ < <(sha256sum "$archive")

awk -v prior="$rust_hash" -v current="$updated_hash" '
    /^%global uke_control_version 3[.]6[.]0$/ {
        print "%global uke_control_version 3.7.0"
        version++; next
    }
    $1 == "echo" && $2 == prior && $3 == "\"%{SOURCE144}\"" {
        print "echo " current " \"%{SOURCE144}\" | sha256sum -c --strict"
        source_rust++; next
    }
    /^%changelog$/ {
        print
        print "* Wed Dec 02 2026 Uke Linux Maintainers - 3.7.0-1"
        print "- Use the supported OEM threshold-only operation for manual charge pairs."
        print ""
        changelog++; next
    }
    { print }
    END { if (version!=1 || source_rust!=1 || changelog!=1) exit 1 }
' "$spec" > "$spec.tmp"
mv -- "$spec.tmp" "$spec"

(
    cd "$work"
    rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
        --define 'use_source_date_epoch_as_buildtime 1' --define '_topdir .' SPECS/uke-control.spec
)
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.7.0-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
