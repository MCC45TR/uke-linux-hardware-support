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

parent_spec_hash=d587d83802a734e8a119a921082536c936226cb86afd9f48bc56bd462f4276aa
rust_archive_hash=70a658ca8f08c7a4b2d01f995c4c6220457ae6aa041ce1a27cacfd5b981432c7
spec_hash=da4a4afafe45c6723ee4eb30020de59e0527a1211c65174a2e6c3ee8213b98a5
source_revision=72965944f0492716226280a876b68c533e115195

work=$(mktemp -d)
packed=
trap 'rm -rf -- "$work"; if [[ -n $packed ]]; then rm -f -- "$packed"; fi' EXIT
mkdir -p "$work"/{archive,SOURCES,SPECS,SRPMS}
bash "$packaging/copr-control-3.0.10-source.sh" "$parent" "$work/parent.src.rpm"
rpm2cpio "$work/parent.src.rpm" | (cd "$work/SOURCES"; cpio --extract --make-directories --quiet --no-absolute-filenames)
spec=$work/SPECS/uke-control.spec
mv -- "$work/SOURCES/uke-control.spec" "$spec"
printf '%s  %s\n' "$parent_spec_hash" "$spec" | sha256sum -c --strict --quiet

archive=$work/SOURCES/ukectl-rust-startup.tar.xz
tar -xJf "$archive" -C "$work/archive"
crate=$work/archive/ukectl
for path in src/bus.rs src/pogo_desktop.rs src/bin/uke-pogo-desktop.rs tests/pogo-desktop-bus-fixture.c; do
    git -C "$repo" show "$source_revision:components/uke-control/ukectl/$path" > "$crate/$path"
    chmod 644 "$crate/$path"
done
test "$(grep -Fxc 'version = "3.0.10"' "$crate/Cargo.toml")" = 1
sed -i 's/^version = "3\.0\.10"$/version = "3.0.11"/' "$crate/Cargo.toml"
! grep -Fxq '[features]' "$crate/Cargo.toml"
test "$(grep -Ec '^(pub )?mod plymouth;$' "$crate/src/lib.rs")" = 1
sed -i '/mod plymouth;$/a pub mod pogo_desktop;' "$crate/src/lib.rs"
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" -C "$work/archive" ukectl
printf '%s  %s\n' "$rust_archive_hash" "$archive" | sha256sum -c --strict --quiet

install -Dm644 "$packaging/pogo-desktop-rust-payload.patch" "$work/SOURCES/pogo-desktop-rust-payload.patch"
patch --batch --forward --fuzz=0 -d "$work/SPECS" -p0 < "$packaging/pogo-desktop-3.0.11-spec.patch"
printf '%s  %s\n' "$spec_hash" "$spec" | sha256sum -c --strict --quiet

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
    --define "_topdir $work" "$spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.0.11-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
