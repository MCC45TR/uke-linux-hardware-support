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

parent_spec_hash=2c78cda6e76f6c1e236b069da1746f046c9326fe6b0e0e8855cd295ca5bc24bc
rust_archive_hash=0a1ae4ffb37cb9c5e9f10b810e21f4e9ea2509bf886c941b862059653c1b8928
spec_hash=503edd8b8da79306d41daa703faf9c5c63305e9bb88afd7ed5d1304d5b890f82
source_revision=d76ec13d5e30f8fa4a08ff873ef6f41b22411717

work=$(mktemp -d)
packed=
trap 'rm -rf -- "$work"; if [[ -n $packed ]]; then rm -f -- "$packed"; fi' EXIT
mkdir -p "$work"/{archive,SOURCES,SPECS,SRPMS}
bash "$packaging/copr-control-3.0.4-source.sh" "$parent" "$work/parent.src.rpm"
rpm2cpio "$work/parent.src.rpm" | (cd "$work/SOURCES"; cpio --extract --make-directories --quiet --no-absolute-filenames)
spec=$work/SPECS/uke-control.spec
mv -- "$work/SOURCES/uke-control.spec" "$spec"
printf '%s  %s\n' "$parent_spec_hash" "$spec" | sha256sum -c --strict --quiet

archive=$work/SOURCES/ukectl-rust-startup.tar.xz
tar -xJf "$archive" -C "$work/archive"
crate=$work/archive/ukectl
path=src/bin/uke-ssc-cache.rs
git -C "$repo" show "$source_revision:components/uke-control/ukectl/$path" > "$crate/$path"
chmod 644 "$crate/$path"
grep -Fxq 'version = "3.0.4"' "$crate/Cargo.toml"
grep -Fxq 'license = "MIT AND Apache-2.0"' "$crate/Cargo.toml"
sed -i -e '/^version = /c\version = "3.0.5"' \
    -e '/^license = /c\license = "MIT AND Apache-2.0 AND GPL-3.0-or-later"' "$crate/Cargo.toml"
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" -C "$work/archive" ukectl
printf '%s  %s\n' "$rust_archive_hash" "$archive" | sha256sum -c --strict --quiet

patch --batch --forward --fuzz=0 -d "$work/SPECS" -p0 < "$packaging/ssc-cache-3.0.5-spec.patch"
printf '%s  %s\n' "$spec_hash" "$spec" | sha256sum -c --strict --quiet

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
    --define "_topdir $work" "$spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.0.5-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
