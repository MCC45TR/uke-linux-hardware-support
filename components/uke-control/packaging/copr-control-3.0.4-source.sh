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

parent_spec_hash=5ec96ee1b00a8187ccf307a3650a6a07d5b6551c75eadd9a368ca23942ed6207
rust_archive_hash=77a42d1d8bd78822f25d8ee99d4f226adfcbe5a87e475c4493a13b35f6d3a882
spec_hash=2c78cda6e76f6c1e236b069da1746f046c9326fe6b0e0e8855cd295ca5bc24bc
source_revision=be4ed1bbf814d962a0626c042e3882f0a90dd4d4

work=$(mktemp -d)
packed=
trap 'rm -rf -- "$work"; if [[ -n $packed ]]; then rm -f -- "$packed"; fi' EXIT
mkdir -p "$work"/{archive,SOURCES,SPECS,SRPMS}
bash "$packaging/copr-control-3.0.3-source.sh" "$parent" "$work/parent.src.rpm"
rpm2cpio "$work/parent.src.rpm" | (cd "$work/SOURCES"; cpio --extract --make-directories --quiet --no-absolute-filenames)
spec=$work/SPECS/uke-control.spec
mv -- "$work/SOURCES/uke-control.spec" "$spec"
printf '%s  %s\n' "$parent_spec_hash" "$spec" | sha256sum -c --strict --quiet

archive=$work/SOURCES/ukectl-rust-startup.tar.xz
tar -xJf "$archive" -C "$work/archive"
crate=$work/archive/ukectl
for path in src/bus.rs src/bus/server.rs src/drm.rs src/led_broker.rs src/usb_port.rs \
        src/bin/uke-usb-port.rs src/bin/uke-nfc-tag.rs tests/check-usb-port.sh tests/usb-drm-fixture.c; do
    directory=$(dirname -- "$crate/$path")
    [[ -d $directory ]] || install -d -m755 -- "$directory"
    git -C "$repo" show "$source_revision:components/uke-control/ukectl/$path" > "$crate/$path"
    chmod 644 "$crate/$path"
done
grep -Fxq 'version = "3.0.3"' "$crate/Cargo.toml"
sed -i 's/^version = "3\.0\.3"$/version = "3.0.4"/' "$crate/Cargo.toml"
grep -Fxq 'pub mod usb;' "$crate/src/lib.rs"
sed -i '/^pub mod usb;$/a pub mod usb_port;' "$crate/src/lib.rs"
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" -C "$work/archive" ukectl
printf '%s  %s\n' "$rust_archive_hash" "$archive" | sha256sum -c --strict --quiet

patch --batch --forward --fuzz=0 -d "$work/SPECS" -p0 < "$packaging/usb-nfc-3.0.4-spec.patch"
printf '%s  %s\n' "$spec_hash" "$spec" | sha256sum -c --strict --quiet

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
    --define "_topdir $work" "$spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.0.4-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
