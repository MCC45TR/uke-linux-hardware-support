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

parent_spec_hash=6fad0004f9f628eec5b203222bbb7d97525097af74eeca57f0ada321acba7b28
rust_archive_hash=0a3e20ddfd89ac45768d6956b6fb856b6d5ecf22277bdeb1c4c40382a7e83073
spec_hash=087851f248f1042f7c59bc87e6875e9cb8497a679c5cb72c5f3e9ad2c89d8249
source_revision=2ab2fdb990e1cdf54d0684833a8da927fd9a5380

work=$(mktemp -d)
packed=
trap 'rm -rf -- "$work"; if [[ -n $packed ]]; then rm -f -- "$packed"; fi' EXIT
mkdir -p "$work"/{archive,SOURCES,SPECS,SRPMS}
bash "$packaging/copr-control-3.0.12-source.sh" "$parent" "$work/parent.src.rpm"
rpm2cpio "$work/parent.src.rpm" | (cd "$work/SOURCES"; cpio --extract --make-directories --quiet --no-absolute-filenames)
spec=$work/SPECS/uke-control.spec
mv -- "$work/SOURCES/uke-control.spec" "$spec"
printf '%s  %s\n' "$parent_spec_hash" "$spec" | sha256sum -c --strict --quiet

archive=$work/SOURCES/ukectl-rust-startup.tar.xz
tar -xJf "$archive" -C "$work/archive"
crate=$work/archive/ukectl
mkdir -m755 "$crate/src/speaker_orientation"
for path in src/login.rs src/speaker_orientation.rs src/speaker_orientation/{alsa,session}.rs \
    src/bin/uke-speaker-orientation.rs tests/speaker-orientation-{abi,wayland}-fixture.c; do
    git -C "$repo" show "$source_revision:components/uke-control/ukectl/$path" > "$crate/$path"
    chmod 644 "$crate/$path"
done
test "$(grep -Fxc 'version = "3.0.12"' "$crate/Cargo.toml")" = 1
sed -i 's/^version = "3\.0\.12"$/version = "3.0.13"/' "$crate/Cargo.toml"
! grep -Fxq '[features]' "$crate/Cargo.toml"
test "$(grep -Fxc 'mod service_event;' "$crate/src/lib.rs")" = 1
sed -i '/^mod service_event;$/a pub mod speaker_orientation;' "$crate/src/lib.rs"
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" -C "$work/archive" ukectl
printf '%s  %s\n' "$rust_archive_hash" "$archive" | sha256sum -c --strict --quiet

patch --batch --forward --fuzz=0 -d "$work/SPECS" -p0 < "$packaging/speaker-orientation-3.0.13-spec.patch"
printf '%s  %s\n' "$spec_hash" "$spec" | sha256sum -c --strict --quiet

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
    --define "_topdir $work" "$spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.0.13-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
