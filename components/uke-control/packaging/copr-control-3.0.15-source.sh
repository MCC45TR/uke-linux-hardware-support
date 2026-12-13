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

parent_spec_hash=5fd504f9636afb0d5a98830d1305badfadf91b3d6f9334500e8c71b714bbdb95
rust_archive_hash=2e0b1db3f8d2c95f703da406ab1d9586f0f6bac16dc8139d1d8676af3098fdc2
spec_hash=1ce6dc4ceed2380415dddec7f9720d2f33b84ed177a385daa47dd0cd74a69e30
source_revision=4f817f7c8e3bbed33c481edb29058c9ea8657e00

work=$(mktemp -d)
packed=
trap 'find "$work" -depth -delete; if [[ -n $packed ]]; then unlink "$packed"; fi' EXIT
mkdir -p "$work"/{archive,SOURCES,SPECS,SRPMS}
bash "$packaging/copr-control-3.0.14-source.sh" "$parent" "$work/parent.src.rpm"
rpm2cpio "$work/parent.src.rpm" | (cd "$work/SOURCES"; cpio --extract --make-directories --quiet --no-absolute-filenames)
spec=$work/SPECS/uke-control.spec
mv -- "$work/SOURCES/uke-control.spec" "$spec"
printf '%s  %s\n' "$parent_spec_hash" "$spec" | sha256sum -c --strict --quiet

archive=$work/SOURCES/ukectl-rust-startup.tar.xz
tar --same-permissions -xJf "$archive" -C "$work/archive"
crate=$work/archive/ukectl
mkdir -m755 "$crate"/src/{battery_collector,battery_model,drm,offline_charge}
for path in src/battery_model.rs src/battery_model/{checkpoint,forecast,profile,session}.rs \
    src/battery_collector.rs src/battery_collector/{entry,report,service,sysfs}.rs src/battery_observer_policy.rs \
    src/offline_boot.rs src/offline_charge.rs src/offline_charge/{entry,input,screen,policy,sampler}.rs \
    src/drm.rs src/drm/offline.rs src/bin/{uke-battery,offline-target-generator,uke-offline-charge}.rs \
    tests/battery-observer-private-bus.sh tests/offline-charge-abi.c; do
    git -C "$repo" show "$source_revision:components/uke-control/ukectl/$path" > "$crate/$path"
    chmod 644 "$crate/$path"
done
test "$(grep -Fxc 'version = "3.0.14"' "$crate/Cargo.toml")" = 1
sed -i 's/^version = "3\.0\.14"$/version = "3.0.15"/' "$crate/Cargo.toml"
test "$(grep -Fxc 'pub mod install_profile;' "$crate/src/lib.rs")" = 1
sed -i '/^pub mod install_profile;$/a pub mod battery_collector;\npub mod offline_boot;\npub mod offline_charge;\nmod battery_model;\nmod battery_observer_policy;' "$crate/src/lib.rs"
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" -C "$work/archive" ukectl
printf '%s  %s\n' "$rust_archive_hash" "$archive" | sha256sum -c --strict --quiet

patch --batch --forward --fuzz=0 -d "$work/SPECS" -p0 < "$packaging/battery-services-3.0.15-spec.patch"
printf '%s  %s\n' "$spec_hash" "$spec" | sha256sum -c --strict --quiet

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
    --define "_topdir $work" "$spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.0.15-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
