#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 2 ]]; then
    printf 'Usage: %s CONTROL_3.1.5_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

packaging=$(dirname -- "$(realpath -e -- "$0")")
previous=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]

previous_hash=2de49d29d42f8088c2bee779babd41b17bc213f4ab37cb5f2fd44e15324e63c8
rust_hash=d3ad7cea4996fc99e3ee7fbc3a6f6e02b38352e47b8e846960532f4a9eb785f5
payload_test_hash=77770b2fdd39a65a0de7bf44cb5f9abe03abb66719bcfabe1cf2fab2da5f42f6
work=$(mktemp -d)
packed=
trap 'find "$work" -depth -delete; if [[ -n $packed ]]; then unlink "$packed"; fi' EXIT
mkdir -p "$work"/{SOURCES,SPECS,SRPMS,archive}

printf '%s  %s\n' "$previous_hash" "$previous" | sha256sum -c --strict
rpm2cpio "$previous" | (cd "$work/SOURCES"; cpio --extract --make-directories --quiet --no-absolute-filenames)
archive=$work/SOURCES/ukectl-rust-startup.tar.xz
spec=$work/SPECS/uke-control.spec
mv -- "$work/SOURCES/uke-control.spec" "$spec"
printf '%s  %s\n' "$rust_hash" "$archive" | sha256sum -c --strict --quiet
tar -xJf "$archive" -C "$work/archive"
crate=$work/archive/ukectl
payload_test=$packaging/../ukectl/tests/native-helpers-payload.sh
printf '%s  %s\n' "$payload_test_hash" "$payload_test" | sha256sum -c --strict --quiet
bash -n "$payload_test"
install -m644 "$payload_test" "$crate/tests/native-helpers-payload.sh"

for manifest in "$crate/Cargo.toml" "$crate/tools/speaker-runtime/Cargo.toml" "$crate/tools/fastrpc-integration/Cargo.toml"; do
    test "$(grep -Fxc 'version = "3.1.5"' "$manifest")" = 1
    sed -i 's/^version = "3\.1\.5"$/version = "3.1.6"/' "$manifest"
done
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" -C "$work/archive" ukectl
read -r next_rust_hash _ < <(sha256sum "$archive")

test "$(grep -Fxc '%global uke_control_version 3.1.5' "$spec")" = 1
test "$(grep -Fc "$rust_hash" "$spec")" = 1
sed -i -e 's/^%global uke_control_version 3\.1\.5$/%global uke_control_version 3.1.6/' \
    -e "s/$rust_hash/$next_rust_hash/" \
    -e '/^%changelog$/a\* Mon Nov 30 2026 Uke Linux Maintainers - 3.1.6-1\n- Correct the combined native helper package verification commands.\n' \
    "$spec"

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' --define "_topdir $work" "$spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.1.6-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
