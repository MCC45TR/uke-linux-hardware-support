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

parent_spec_hash=ec0debf26295fd76c002787b864e3e376e61d73df4c950a1b1e9ad58dd365c68
rust_archive_hash=1344f746728546b8aafa150a7be20fdd58ea0ccedb3b253a030ec02738794907
spec_hash=d587d83802a734e8a119a921082536c936226cb86afd9f48bc56bd462f4276aa
source_revision=41331346f2a744b238a13bf9651904b9deccc5f6

work=$(mktemp -d)
packed=
trap 'rm -rf -- "$work"; if [[ -n $packed ]]; then rm -f -- "$packed"; fi' EXIT
mkdir -p "$work"/{archive,SOURCES,SPECS,SRPMS}
bash "$packaging/copr-control-3.0.9-source.sh" "$parent" "$work/parent.src.rpm"
rpm2cpio "$work/parent.src.rpm" | (cd "$work/SOURCES"; cpio --extract --make-directories --quiet --no-absolute-filenames)
spec=$work/SPECS/uke-control.spec
mv -- "$work/SOURCES/uke-control.spec" "$spec"
printf '%s  %s\n' "$parent_spec_hash" "$spec" | sha256sum -c --strict --quiet

archive=$work/SOURCES/ukectl-rust-startup.tar.xz
tar -xJf "$archive" -C "$work/archive"
crate=$work/archive/ukectl
mkdir -m755 "$crate/src/motion"
for path in src/bus.rs src/bus/server.rs src/login.rs src/motion/{mod,sample,ownership,journal,iio,tests,broker,event}.rs \
    src/bin/uke-motion.rs tests/motion-rust-bus-fixture.c; do
    git -C "$repo" show "$source_revision:components/uke-control/ukectl/$path" > "$crate/$path"
    chmod 644 "$crate/$path"
done
test "$(grep -Fxc 'version = "3.0.9"' "$crate/Cargo.toml")" = 1
sed -i 's/^version = "3\.0\.9"$/version = "3.0.10"/' "$crate/Cargo.toml"
# The production manifest supplies the backend unconditionally.
! grep -Fxq '[features]' "$crate/Cargo.toml"
test "$(grep -Fxc 'mod microphone_graph;' "$crate/src/lib.rs")" = 1
sed -i '/^mod microphone_graph;$/a pub mod motion;' "$crate/src/lib.rs"
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" -C "$work/archive" ukectl
printf '%s  %s\n' "$rust_archive_hash" "$archive" | sha256sum -c --strict --quiet

install -Dm644 "$packaging/motion-rust-payload.patch" "$work/SOURCES/motion-rust-payload.patch"
patch --batch --forward --fuzz=0 -d "$work/SPECS" -p0 < "$packaging/motion-3.0.10-spec.patch"
printf '%s  %s\n' "$spec_hash" "$spec" | sha256sum -c --strict --quiet

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
    --define "_topdir $work" "$spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.0.10-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
