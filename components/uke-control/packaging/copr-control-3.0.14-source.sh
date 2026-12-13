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

parent_spec_hash=087851f248f1042f7c59bc87e6875e9cb8497a679c5cb72c5f3e9ad2c89d8249
rust_archive_hash=fff7ec1f0a793b749cca8fed1b2c5df04ce7ff1eabcb3952e60372c07e5386c9
spec_hash=5fd504f9636afb0d5a98830d1305badfadf91b3d6f9334500e8c71b714bbdb95
source_revision=ec56276b555822e9f89f0b1775cf5d24f6bc03cd

work=$(mktemp -d)
packed=
trap 'find "$work" -depth -delete; if [[ -n $packed ]]; then unlink "$packed"; fi' EXIT
mkdir -p "$work"/{archive,SOURCES,SPECS,SRPMS}
bash "$packaging/copr-control-3.0.13-source.sh" "$parent" "$work/parent.src.rpm"
rpm2cpio "$work/parent.src.rpm" | (cd "$work/SOURCES"; cpio --extract --make-directories --quiet --no-absolute-filenames)
spec=$work/SPECS/uke-control.spec
mv -- "$work/SOURCES/uke-control.spec" "$spec"
printf '%s  %s\n' "$parent_spec_hash" "$spec" | sha256sum -c --strict --quiet

archive=$work/SOURCES/ukectl-rust-startup.tar.xz
tar --same-permissions -xJf "$archive" -C "$work/archive"
crate=$work/archive/ukectl
mkdir -m755 "$crate/src/install_profile"
for path in src/install_profile.rs src/install_profile/{platform,stored,configuration,clock_floor,counter_clock,counter_platform,secure_rtc,rtc_platform,entry}.rs \
    src/bin/uke-install-profile.rs tests/install-profile-{btrfs,rtc}-abi.c; do
    git -C "$repo" show "$source_revision:components/uke-control/ukectl/$path" > "$crate/$path"
    chmod 644 "$crate/$path"
done
test "$(grep -Fxc 'version = "3.0.13"' "$crate/Cargo.toml")" = 1
sed -i 's/^version = "3\.0\.13"$/version = "3.0.14"/' "$crate/Cargo.toml"
test "$(grep -Fxc 'pub mod speaker_orientation;' "$crate/src/lib.rs")" = 1
sed -i '/^pub mod speaker_orientation;$/a pub mod install_profile;' "$crate/src/lib.rs"
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" -C "$work/archive" ukectl
printf '%s  %s\n' "$rust_archive_hash" "$archive" | sha256sum -c --strict --quiet

patch --batch --forward --fuzz=0 -d "$work/SPECS" -p0 < "$packaging/install-profile-3.0.14-spec.patch"
printf '%s  %s\n' "$spec_hash" "$spec" | sha256sum -c --strict --quiet

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
    --define "_topdir $work" "$spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.0.14-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
