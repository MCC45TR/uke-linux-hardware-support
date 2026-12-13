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

parent_spec_hash=1ce6dc4ceed2380415dddec7f9720d2f33b84ed177a385daa47dd0cd74a69e30
rust_archive_hash=0947dfdd5e25b9c09dfb4c32579200db46878ff62aeee954af0dea4c58fa24ab
spec_hash=24ecbdd5f82a2fdc01e2228db71c22dea76704009b12ea6895b7a68b149091be
source_revision=2824449db263efe707c489b2426b2bf9390e48a0
work=$(mktemp -d)
packed=
trap 'find "$work" -depth -delete; if [[ -n $packed ]]; then unlink "$packed"; fi' EXIT
mkdir -p "$work"/{archive,SOURCES,SPECS,SRPMS}
bash "$packaging/copr-control-3.0.15-source.sh" "$parent" "$work/parent.src.rpm"
rpm2cpio "$work/parent.src.rpm" | (cd "$work/SOURCES"; cpio --extract --make-directories --quiet --no-absolute-filenames)
spec=$work/SPECS/uke-control.spec
mv -- "$work/SOURCES/uke-control.spec" "$spec"
printf '%s  %s\n' "$parent_spec_hash" "$spec" | sha256sum -c --strict --quiet

archive=$work/SOURCES/ukectl-rust-startup.tar.xz
tar --same-permissions -xJf "$archive" -C "$work/archive"
crate=$work/archive/ukectl
mkdir -m755 "$crate/src/charge_backend"
for path in src/charge_backend.rs src/charge_backend/{entry,platform,policy,profile,records,report,session}.rs \
    src/bin/uke-charge-control.rs src/{battery_collector,battery_pd_contract,battery_provider,qualification_record,sha256}.rs \
    src/battery_model/profile.rs src/offline_charge/sampler.rs src/update_status/disk.rs \
    tests/charge-control-command-parity.sh tests/charge-profile-reference.cpp; do
    git -C "$repo" show "$source_revision:components/uke-control/ukectl/$path" > "$crate/$path"
    chmod 644 "$crate/$path"
done
test "$(grep -Fxc 'version = "3.0.15"' "$crate/Cargo.toml")" = 1
sed -i 's/^version = "3\.0\.15"$/version = "3.0.16"/' "$crate/Cargo.toml"
test "$(grep -Fxc 'pub mod battery_collector;' "$crate/src/lib.rs")" = 1
sed -i '/^pub mod battery_collector;$/a mod battery_pd_contract;\nmod battery_provider;\npub mod charge_backend;\nmod qualification_record;\nmod sha256;' "$crate/src/lib.rs"
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" -C "$work/archive" ukectl
printf '%s  %s\n' "$rust_archive_hash" "$archive" | sha256sum -c --strict --quiet

patch --batch --forward --fuzz=0 -d "$work/SPECS" -p0 < "$packaging/charge-control-3.0.16-spec.patch"
printf '%s  %s\n' "$spec_hash" "$spec" | sha256sum -c --strict --quiet

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
    --define "_topdir $work" "$spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.0.16-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
