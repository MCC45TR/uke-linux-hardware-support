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

parent_spec_hash=24ecbdd5f82a2fdc01e2228db71c22dea76704009b12ea6895b7a68b149091be
rust_archive_hash=580ff670738a29a8dbd8a0089e2e0a7460359cdac71f4920513d0556cd30c20c
spec_hash=897aab2932e07343900609ead281e0bb1df0590e6cbd4c8387c3e079e8595b1b
source_revision=7feab2b83e12cb194a5b95699aaef1606612539d
work=$(mktemp -d)
packed=
trap 'find "$work" -depth -delete; if [[ -n $packed ]]; then unlink "$packed"; fi' EXIT
mkdir -p "$work"/{archive,maintenance,SOURCES,SPECS,SRPMS}
bash "$packaging/copr-control-3.0.16-source.sh" "$parent" "$work/parent.src.rpm"
rpm2cpio "$work/parent.src.rpm" | (cd "$work/SOURCES"; cpio --extract --make-directories --quiet --no-absolute-filenames)
# Admit the exact published maintenance release that introduced the speaker rule.
printf '%s  %s\n' 75b41497889be5346f86944f7d187e4b0a65c81fb77d3ce6e5a9fd756176e2fc "$maintenance" | sha256sum -c --strict --quiet
asset=uke-control-speaker-discovery.tar.xz
rpm2cpio "$maintenance" | (cd "$work/maintenance"; cpio --extract --make-directories --quiet --no-absolute-filenames)
cp -- "$work/maintenance/$asset" "$work/SOURCES/$asset"
printf '%s  %s\n' 9881d01e80de1972e9bb71aabde3a7b93722c5c7a07c3642c6fe06d862e3ae97 "$work/SOURCES/$asset" | sha256sum -c --strict --quiet
spec=$work/SPECS/uke-control.spec
mv -- "$work/SOURCES/uke-control.spec" "$spec"
printf '%s  %s\n' "$parent_spec_hash" "$spec" | sha256sum -c --strict --quiet

archive=$work/SOURCES/ukectl-rust-startup.tar.xz
tar --same-permissions -xJf "$archive" -C "$work/archive"
crate=$work/archive/ukectl
# Forward-port the same published KScreen locale fix to the native runtime.
kscreen_revision=6d24effb
for path in src/{plasma,process,refresh}.rs src/dock/plasma.rs; do
    git -C "$repo" show "$kscreen_revision:components/uke-control/ukectl/$path" > "$crate/$path"
done
speaker=$crate/tools/speaker-runtime
mkdir -p -m755 "$speaker"
git -C "$repo" archive "$source_revision:components/uke-control/speaker-runtime" | tar -xf - -C "$speaker"
test "$(grep -Fxc 'version = "3.0.0"' "$speaker/Cargo.toml")" = 1
sed -i 's/^version = "3\.0\.0"$/version = "3.0.17"/' "$speaker/Cargo.toml"
test "$(grep -Fxc 'version = "3.0.16"' "$crate/Cargo.toml")" = 1
sed -i 's/^version = "3\.0\.16"$/version = "3.0.17"/' "$crate/Cargo.toml"
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" -C "$work/archive" ukectl
printf '%s  %s\n' "$rust_archive_hash" "$archive" | sha256sum -c --strict --quiet

patch --batch --forward --fuzz=0 -d "$work/SPECS" -p0 < "$packaging/speaker-runtime-3.0.17-spec.patch"
printf '%s  %s\n' "$spec_hash" "$spec" | sha256sum -c --strict --quiet

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
    --define "_topdir $work" "$spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.0.17-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
