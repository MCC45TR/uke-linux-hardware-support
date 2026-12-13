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

parent_spec_hash=da4a4afafe45c6723ee4eb30020de59e0527a1211c65174a2e6c3ee8213b98a5
rust_archive_hash=fcfe5116792f37a24a5560e584ccf87876c58ad34f1f8c8f15751c101fe021eb
spec_hash=6fad0004f9f628eec5b203222bbb7d97525097af74eeca57f0ada321acba7b28
source_revision=89629866332cc42c461e5c88dcf324535ca11a56

work=$(mktemp -d)
packed=
trap 'rm -rf -- "$work"; if [[ -n $packed ]]; then rm -f -- "$packed"; fi' EXIT
mkdir -p "$work"/{archive,SOURCES,SPECS,SRPMS}
bash "$packaging/copr-control-3.0.11-source.sh" "$parent" "$work/parent.src.rpm"
rpm2cpio "$work/parent.src.rpm" | (cd "$work/SOURCES"; cpio --extract --make-directories --quiet --no-absolute-filenames)
spec=$work/SPECS/uke-control.spec
mv -- "$work/SOURCES/uke-control.spec" "$spec"
printf '%s  %s\n' "$parent_spec_hash" "$spec" | sha256sum -c --strict --quiet

archive=$work/SOURCES/ukectl-rust-startup.tar.xz
tar -xJf "$archive" -C "$work/archive"
crate=$work/archive/ukectl
mkdir -m755 "$crate/src/dock"
unlink "$crate/src/motion/event.rs"
for path in src/{bus,login,process,service_event}.rs src/motion/{mod,broker}.rs \
    src/dock/{layout,controller,mod,mutter,plasma,session,tests}.rs src/bin/uke-display-dock.rs src/bin/uke-touchscreen.rs tests/display-dock-bus-fixture.c; do
    git -C "$repo" show "$source_revision:components/uke-control/ukectl/$path" > "$crate/$path"
    chmod 644 "$crate/$path"
done
test "$(grep -Fxc 'version = "3.0.11"' "$crate/Cargo.toml")" = 1
sed -i 's/^version = "3\.0\.11"$/version = "3.0.12"/' "$crate/Cargo.toml"
! grep -Fxq '[features]' "$crate/Cargo.toml"
test "$(grep -Fxc 'pub mod display;' "$crate/src/lib.rs")" = 1
test "$(grep -Fxc 'pub mod sensors;' "$crate/src/lib.rs")" = 1
sed -i -e '/^pub mod display;$/a pub mod dock;' -e '/^pub mod sensors;$/a mod service_event;' "$crate/src/lib.rs"
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" -C "$work/archive" ukectl
printf '%s  %s\n' "$rust_archive_hash" "$archive" | sha256sum -c --strict --quiet

patch --batch --forward --fuzz=0 -d "$work/SPECS" -p0 < "$packaging/display-dock-3.0.12-spec.patch"
printf '%s  %s\n' "$spec_hash" "$spec" | sha256sum -c --strict --quiet

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
    --define "_topdir $work" "$spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.0.12-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
