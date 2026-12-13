#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C
if [[ $# != 2 ]]; then
    printf 'Usage: %s CONTROL_3.1.6_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi
repo=$(git -C "$(dirname -- "$(realpath -e -- "$0")")" rev-parse --show-toplevel)
previous=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]
base=3d8fd138
revision=9124932eedbf901b5d807145bdd05bf16614d9cf
parent_hash=4b06d1215c3f74943c1bc7b0edf2da0b6c894abbcf43e1c94041f8c4480ce5c6
archive_hash=e888bc33543ae54628b1f81d2a67c8cd4861fc3e5c5862aee716bf4f0192509c
work=$(mktemp -d)
trap 'find "$work" -depth -delete' EXIT
mkdir -p "$work"/{SOURCES,SPECS,SRPMS,archive}
printf '%s  %s\n' "$parent_hash" "$previous" | sha256sum --check --strict
rpm2cpio "$previous" | (cd "$work/SOURCES"; cpio --extract --make-directories --quiet --no-absolute-filenames)
archive=$work/SOURCES/ukectl-rust-startup.tar.xz
spec=$work/SPECS/uke-control.spec
mv -- "$work/SOURCES/uke-control.spec" "$spec"
printf '%s  %s\n' "$archive_hash" "$archive" | sha256sum --check --strict
tar -xJf "$archive" -C "$work/archive"
crate=$work/archive/ukectl
prefix=components/uke-control/ukectl
git -C "$repo" diff --relative="$prefix" "$base" "$revision" -- "$prefix/src" "$prefix/data" "$prefix/tests/public_cli.rs" "$prefix/tests/tui_contract.rs" "$prefix/tests/check-installed-cli.sh" \
    ":(exclude)$prefix/src/lib.rs" > "$work/thresholds.patch"
[[ $(grep -c '^diff --git ' "$work/thresholds.patch") == 11 ]]
git -C "$crate" apply --check "$work/thresholds.patch"
git -C "$crate" apply "$work/thresholds.patch"
git -C "$crate" apply --reverse --check "$work/thresholds.patch"
test "$(grep -Fxc 'pub mod actions;' "$crate/src/lib.rs")" = 1
! grep -Fxq 'mod charge_thresholds;' "$crate/src/lib.rs"
sed -i '/^pub mod actions;$/a mod charge_thresholds;' "$crate/src/lib.rs"
for manifest in "$crate/Cargo.toml" "$crate/tools/speaker-runtime/Cargo.toml" "$crate/tools/fastrpc-integration/Cargo.toml"; do
    test "$(grep -Fxc 'version = "3.1.6"' "$manifest")" = 1
    sed -i 's/^version = "3\.1\.6"$/version = "3.2.2"/' "$manifest"
done
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" -C "$work/archive" ukectl
read -r next_archive_hash _ < <(sha256sum "$archive")
test "$(grep -Fxc '%global uke_control_version 3.1.6' "$spec")" = 1
test "$(grep -Fc "$archive_hash" "$spec")" = 1
test "$(grep -Fxc 'Provides: uke-control(frontend-v1) = 1' "$spec")" = 1
test "$(grep -Fc 'charge_backend:: -- --nocapture' "$spec")" = 1

sed -i -e 's/^%global uke_control_version 3\.1\.6$/%global uke_control_version 3.2.2/' \
    -e "s/$archive_hash/$next_archive_hash/" \
    -e '/^Provides: uke-control(frontend-v1) = 1$/a Provides: uke-control(charge-threshold-pair-v1) = 1' \
    -e '/^%changelog$/a\* Mon Nov 30 2026 Uke Linux Maintainers - 3.2.2-1\n- Apply both battery thresholds through the guarded pair operation.\n' \
    "$spec"
rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' --define "_topdir $work" "$spec"
install -m644 "$work/SRPMS/uke-control-3.2.2-1.fc46.src.rpm" "$output"
