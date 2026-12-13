#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 2 ]]; then
    printf 'Usage: %s SIGNED_CONTROL_3.0.1_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

packaging=$(dirname -- "$(realpath -e -- "$0")")
repo=$(git -C "$packaging" rev-parse --show-toplevel)
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]

parent_spec_hash=1a8a4ba37280252642ddf106af1cf91185b5b34872e472c2e1cb9115c9193d23
rust_archive_hash=3e4f42057e5892b56303210204b907fd4dd876aff713cf5b1584d113138993f3
spec_hash=5ec96ee1b00a8187ccf307a3650a6a07d5b6551c75eadd9a368ca23942ed6207
source_revision=07a04b78a89f7df1e5a4a822b42c2fb855577ec8

work=$(mktemp -d)
packed=
trap 'rm -rf -- "$work"; if [[ -n $packed ]]; then rm -f -- "$packed"; fi' EXIT
mkdir -p "$work"/{archive,SOURCES,SPECS,SRPMS}
bash "$packaging/copr-control-3.0.2-source.sh" "$parent" "$work/parent.src.rpm"
rpm2cpio "$work/parent.src.rpm" | (cd "$work/SOURCES"; cpio --extract --make-directories --quiet --no-absolute-filenames)
spec=$work/SPECS/uke-control.spec
mv -- "$work/SOURCES/uke-control.spec" "$spec"
printf '%s  %s\n' "$parent_spec_hash" "$spec" | sha256sum -c --strict --quiet

archive=$work/SOURCES/ukectl-rust-startup.tar.xz
tar -xJf "$archive" -C "$work/archive"
crate=$work/archive/ukectl
for path in src/bus.rs src/boot_notice.rs src/bin/boot-notify.rs src/bin/uke-boot-status.rs tests/boot-notify-fixture.c; do
    git -C "$repo" show "$source_revision:components/uke-control/ukectl/$path" > "$crate/$path"
    chmod 644 "$crate/$path"
done
grep -Fxq 'version = "3.0.2"' "$crate/Cargo.toml"
sed -i 's/^version = "3\.0\.2"$/version = "3.0.3"/' "$crate/Cargo.toml"
grep -Fxq 'pub mod boot;' "$crate/src/lib.rs"
sed -i '/^pub mod boot;$/a pub mod boot_notice;' "$crate/src/lib.rs"
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" -C "$work/archive" ukectl
printf '%s  %s\n' "$rust_archive_hash" "$archive" | sha256sum -c --strict --quiet

patch --batch --forward --fuzz=0 -d "$work/SPECS" -p0 < "$packaging/boot-tools-3.0.3-spec.patch"
printf '%s  %s\n' "$spec_hash" "$spec" | sha256sum -c --strict --quiet

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
    --define "_topdir $work" "$spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.0.3-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
