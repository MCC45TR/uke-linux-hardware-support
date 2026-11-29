#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C
umask 077

if [[ $# != 2 ]]; then
    printf 'Usage: %s SIGNED_CONTROL_3.0.0_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

packaging=$(dirname -- "$(realpath -e -- "$0")")
repo=$(git -C "$packaging" rev-parse --show-toplevel)
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]

parent_hash=2d4abd5194f01da3bb68bcba81ca65f5ccd56a9912954030d48f0a6297dd9094
parent_spec_hash=18cf5e5cdaae79847f980182cd1672f5bd31503b824d5a19d5268e8c617abe2f
parent_rust_hash=f8e9901d20f6f3eaf880ae1b1b79279198a02b799c6795f125885da22abfd5b7
rust_hash=c2a187b9de508d76c63a1742615b5a53cbbd07f11cb0fa1fec2a980bf9027199
order_hash=00ace6bccc6d47dd7b8d1b401c1f9b4a8a225c5b494eb6439ad005af18cbaa7b
spec_hash=ec0780933157564019dd4cbdac6ac1e48f0e4064f3436274593965e0bf751d15
key_fingerprint=2204a661ea630a5303500085538797e72a3e4eca

work=$(mktemp -d)
publish=
trap 'rm -rf -- "$work"; if [[ -n $publish ]]; then rm -f -- "$publish"; fi' EXIT
mkdir "$work"/{rpmdb,SOURCES,SPECS,SRPMS,rust,order}
printf '%s  %s\n' "$parent_hash" "$parent" | sha256sum -c --strict --quiet
rpmkeys --dbpath "$work/rpmdb" --import "$repo/packaging/families/control-gui/copr-public-key.asc"
rpmkeys --dbpath "$work/rpmdb" --checksig -v "$parent" > "$work/signature"
[[ $(grep -Fc "$key_fingerprint: OK" "$work/signature") == 2 ]]
parent_identity=$(rpm --dbpath "$work/rpmdb" -qp --qf '%{NAME}-%{VERSION}-%{RELEASE}.%{ARCH} %{SOURCEPACKAGE}' "$parent")
[[ $parent_identity == 'uke-control-3.0.0-1.fc46.aarch64 1' ]]
rpm2cpio "$parent" | (cd "$work/SOURCES"; cpio --extract --make-directories --quiet --no-absolute-filenames)
mv -- "$work/SOURCES/uke-control.spec" "$work/parent.spec"
rust_source=$work/SOURCES/ukectl-rust-startup.tar.xz
printf '%s  %s\n' "$parent_spec_hash" "$work/parent.spec" "$parent_rust_hash" "$rust_source" |
    sha256sum -c --strict --quiet

tar --no-same-permissions -xJf "$rust_source" -C "$work/rust"
sed -i 's/^version = "3\.0\.0"$/version = "3.0.1"/' "$work/rust/ukectl/Cargo.toml"
archive_args=(--sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner)
tar "${archive_args[@]}" -cJf "$rust_source" -C "$work/rust" ukectl

order_source=$work/SOURCES/uke-control-journal-boot-order.tar.xz
order_files=$packaging/journal-boot-order
chmod 755 "$work/order"
install -m600 "$order_files"/{40-uke-swap-ready.conf,75-uke-clock-floor.conf,uke-clock-restore.service} "$work/order/"
install -m644 "$order_files/parent.sha256" "$work/order/"
install -m755 "$order_files/install.sh" "$work/order/"
tar "${archive_args[@]}" -cJf "$order_source" -C "$work/order" .

spec=$work/SPECS/uke-control.spec
sed -e 's/^%global uke_control_version 3\.0\.0$/%global uke_control_version 3.0.1/' \
    -e "s/^echo $parent_rust_hash /echo $rust_hash /" \
    -e '/^%changelog$/a\* Mon Nov 30 2026 Uke Linux Maintainers - 3.0.1-1\n- Restore known UTC before calendar timers and order OOMD after swap.\n' \
    "$work/parent.spec" > "$spec"
bash "$packaging/fold-journal-boot-order-spec.sh" "$spec"

printf '%s  %s\n' "$rust_hash" "$rust_source" "$order_hash" "$order_source" "$spec_hash" "$spec" |
    sha256sum -c --strict --quiet
rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
    --define "_topdir $work" "$spec"
publish=$(mktemp --tmpdir="$(dirname -- "$output")" .uke-control-3.0.1.XXXXXXXX)
install -m644 "$work/SRPMS/uke-control-3.0.1-1.fc46.src.rpm" "$publish"
ln -T -- "$publish" "$output"
