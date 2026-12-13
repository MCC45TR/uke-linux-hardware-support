#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 2 ]]; then
    printf 'Usage: %s PREPARED_CONTROL_3.12.0_NIGHT_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

component=$(realpath -e "$(dirname -- "$0")/..")
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]
parent_hash=4da39f723324d61839cdd8cbbe84b09986976a5e48836a54905ce552a94f374a
rust_hash=0df78026dc0a384e7cd5d0a8a88b0a0068071b0590d109989e7338aa7255ea96
epoch=1796256000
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
grep -Fxq 'version = "3.12.0"' "$work/archive/ukectl/Cargo.toml"

# These changes apply on top of the separately reviewed night-charging leaf.
for change in 76d27a178add7e083699365b76b6d2e93d6ba33b 0e71ced5e00fb5fc9bd8c497513bfe191b6bfb5c; do
    git -C "$component" show --format= --unified=1 "$change" -- ':(top)components/uke-control/ukectl' |
        (cd "$work/archive"; git apply -p3)
done
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" \
    -C "$work/archive" ukectl
read -r updated_hash _ < <(sha256sum "$archive")

(cd "$work/SPECS"; git apply "$component/packaging/playback-fallback-spec.patch")
for input in src/uke-playback-fallback.lua packaging/97-uke-playback-fallback.conf \
    tests/playback-fallback.sh docs/guides/audio-fallback.md
do
    target="$work/SOURCES/${input##*/}"
    [[ ! -e $target && ! -L $target ]]
    install -m644 "$component/$input" "$target"
    touch --date="@$epoch" "$target"
done
awk -v prior="$rust_hash" -v current="$updated_hash" '
    $1 == "echo" && $2 == prior && $3 == "\"%{SOURCE144}\"" {
        print "echo " current " \"%{SOURCE144}\" | sha256sum -c --strict"
        source_rust++; next
    }
    /^\* Thu Dec 03 2026 Uke Linux Maintainers - 3[.]12[.]0-1$/ {
        print
        print "- Record a selected camera with the Iris H.264 encoder."
        print "- Apply background I/O limits to a selected physical disk."
        print "- Allow an ordered playback fallback in stock WirePlumber."
        changelog++; next
    }
    { print }
    END { if (source_rust!=1 || changelog!=1) exit 1 }
' "$spec" > "$spec.tmp"
mv -- "$spec.tmp" "$spec"
touch --date="@$epoch" "$spec" "$archive"

(
    cd "$work"
    rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
        --define 'use_source_date_epoch_as_buildtime 1' --define '_topdir .' SPECS/uke-control.spec
)
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.12.0-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
