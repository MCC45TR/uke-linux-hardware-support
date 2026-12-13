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

parent_spec_hash=fab5d0dc2a59e225a75aa6e2126ea93fa039f812883a248b3fbfdb7f381b7f13
rust_archive_hash=b67045f133b7b547e9158c397849c9f927f6a7a618fdceb23febc65c7b902eda
spec_hash=ec0debf26295fd76c002787b864e3e376e61d73df4c950a1b1e9ad58dd365c68
source_revision=e29f2adf62913371567ff85bc7090379f555a6d0

work=$(mktemp -d)
packed=
trap 'rm -rf -- "$work"; if [[ -n $packed ]]; then rm -f -- "$packed"; fi' EXIT
mkdir -p "$work"/{archive,SOURCES,SPECS,SRPMS}
bash "$packaging/copr-control-3.0.8-source.sh" "$parent" "$work/parent.src.rpm"
rpm2cpio "$work/parent.src.rpm" | (cd "$work/SOURCES"; cpio --extract --make-directories --quiet --no-absolute-filenames)
spec=$work/SPECS/uke-control.spec
mv -- "$work/SOURCES/uke-control.spec" "$spec"
printf '%s  %s\n' "$parent_spec_hash" "$spec" | sha256sum -c --strict --quiet

archive=$work/SOURCES/ukectl-rust-startup.tar.xz
tar -xJf "$archive" -C "$work/archive"
crate=$work/archive/ukectl
for path in src/vrr.rs src/bin/uke-vrr-min-load.rs src/bin/uke-hardware-policy.rs src/bin/uke-ddc-config.rs; do
    git -C "$repo" show "$source_revision:components/uke-control/ukectl/$path" > "$crate/$path"
    chmod 644 "$crate/$path"
done
grep -Fxq 'version = "3.0.8"' "$crate/Cargo.toml"
sed -i 's/^version = "3\.0\.8"$/version = "3.0.9"/' "$crate/Cargo.toml"
# The packaged crate always includes the backend dependencies.
! grep -Fxq "[features]" "$crate/Cargo.toml"
gate='#[cfg(feature = "backend")]'
test "$(grep -Fxc "$gate" "$crate/src/lib.rs")" = 1
grep -B1 -Fx 'pub mod power_profile_ready;' "$crate/src/lib.rs" | grep -Fxq "$gate"
sed -i '/^#\[cfg(feature = "backend")\]$/d' "$crate/src/lib.rs"
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" -C "$work/archive" ukectl
printf '%s  %s\n' "$rust_archive_hash" "$archive" | sha256sum -c --strict --quiet

patch --batch --forward --fuzz=0 -d "$work/SPECS" -p0 < "$packaging/suspend-display-3.0.9-spec.patch"
printf '%s  %s\n' "$spec_hash" "$spec" | sha256sum -c --strict --quiet

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
    --define "_topdir $work" "$spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.0.9-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
