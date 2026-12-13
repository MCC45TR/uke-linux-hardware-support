#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 3 ]]; then
    printf 'Usage: %s SIGNED_CONTROL_3.0.1_SRPM SIGNED_CONTROL_3.0.2_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

packaging=$(dirname -- "$(realpath -e -- "$0")")
repo=$(git -C "$packaging" rev-parse --show-toplevel)
parent=$(realpath -e -- "$1")
maintenance=$(realpath -e -- "$2")
output=$(realpath -m -- "$3")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]

parent_spec_hash=897aab2932e07343900609ead281e0bb1df0590e6cbd4c8387c3e079e8595b1b
rust_archive_hash=50cc8849c43510ceaf7f39550d448b002f290f918df4f5f163d9d386f8b91d9b
spec_hash=547f7b255efbfae42f3be6a1f56ca723f059502e06ecaa7ee7372e545f8a06ff
source_revision=50308dfcb50b34b611b91907262201e56ddc5641
work=$(mktemp -d)
packed=
trap 'find "$work" -depth -delete; if [[ -n $packed ]]; then unlink "$packed"; fi' EXIT
mkdir -p "$work"/{archive,SOURCES,SPECS,SRPMS}
bash "$packaging/copr-control-3.0.17-source.sh" "$parent" "$maintenance" "$work/parent.src.rpm"
rpm2cpio "$work/parent.src.rpm" | (cd "$work/SOURCES"; cpio --extract --make-directories --quiet --no-absolute-filenames)
spec=$work/SPECS/uke-control.spec
mv -- "$work/SOURCES/uke-control.spec" "$spec"
printf '%s  %s\n' "$parent_spec_hash" "$spec" | sha256sum -c --strict --quiet

archive=$work/SOURCES/ukectl-rust-startup.tar.xz
tar --same-permissions -xJf "$archive" -C "$work/archive"
crate=$work/archive/ukectl
mkdir -m755 "$crate/src/managed_firmware"
for path in src/managed_firmware.rs src/managed_firmware/{entry,fat,idle,images,logical,profiles,publish,stock,storage}.rs \
    src/bin/uke-cdsp-pogo-firmware.rs tests/cdsp-firmware-{loop-abi.c,command-parity.sh}; do
    git -C "$repo" show "$source_revision:components/uke-control/ukectl/$path" > "$crate/$path"
    chmod 644 "$crate/$path"
done
for manifest in "$crate/Cargo.toml" "$crate/tools/speaker-runtime/Cargo.toml"; do
    test "$(grep -Fxc 'version = "3.0.17"' "$manifest")" = 1
    sed -i 's/^version = "3\.0\.17"$/version = "3.0.18"/' "$manifest"
done
test "$(grep -Fxc 'pub mod charge_backend;' "$crate/src/lib.rs")" = 1
sed -i '/^pub mod charge_backend;$/a pub mod managed_firmware;' "$crate/src/lib.rs"
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" -C "$work/archive" ukectl
printf '%s  %s\n' "$rust_archive_hash" "$archive" | sha256sum -c --strict --quiet

patch --batch --forward --fuzz=0 -d "$work/SPECS" -p0 < "$packaging/cdsp-firmware-3.0.18-spec.patch"
printf '%s  %s\n' "$spec_hash" "$spec" | sha256sum -c --strict --quiet

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
    --define "_topdir $work" "$spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.0.18-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
