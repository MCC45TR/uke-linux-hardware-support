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

parent_spec_hash=42539ab156ae3959e1bfbfccaa4a57aae591113e4168e1a8097c2537862a7357
rust_archive_hash=a4d1e14c3dbddf758971c81ec837d65dd2a943841e5ab8aafca1865bd26589da
spec_hash=71888069945de2d6fa86d003964614ad8ee0dc59874bd749a6a46b26d1d1f86d
gain_revision=46d77057d980273769fd07d9d540b35ee5bd58cd
cache_revision=39e4183762a129221914dbe991e66e5924751b23
fastrpc_revision=22d8dabd5c07a225c0eedf4dc118f2fc8134c6ce
work=$(mktemp -d)
packed=
trap 'find "$work" -depth -delete; if [[ -n $packed ]]; then unlink "$packed"; fi' EXIT
mkdir -p "$work"/{archive,SOURCES,SPECS,SRPMS}
bash "$packaging/copr-control-3.0.19-source.sh" "$parent" "$maintenance" "$work/parent.src.rpm"
rpm2cpio "$work/parent.src.rpm" | (cd "$work/SOURCES"; cpio --extract --make-directories --quiet --no-absolute-filenames)
spec=$work/SPECS/uke-control.spec
mv -- "$work/SOURCES/uke-control.spec" "$spec"
printf '%s  %s\n' "$parent_spec_hash" "$spec" | sha256sum -c --strict --quiet

archive=$work/SOURCES/ukectl-rust-startup.tar.xz
tar --same-permissions -xJf "$archive" -C "$work/archive"
crate=$work/archive/ukectl
component=components/uke-control
for path in src/process.rs src/speaker_preflight.rs src/bin/uke-speaker-gain-preflight.rs; do
    git -C "$repo" show "$gain_revision:$component/ukectl/$path" > "$crate/$path"
    chmod 644 "$crate/$path"
done
test "$(grep -Fxc 'mod process;' "$crate/src/lib.rs")" = 1
sed -i '/^mod process;$/a pub mod speaker_preflight;' "$crate/src/lib.rs"

speaker=$crate/tools/speaker-runtime
mkdir -m755 "$speaker/src/bin"
for path in src/lib.rs src/acdb.rs src/cache.rs src/bin/uke-speaker-prepare-data.rs; do
    git -C "$repo" show "$cache_revision:$component/speaker-runtime/$path" > "$speaker/$path"
    chmod 644 "$speaker/$path"
done
fastrpc=$crate/tools/fastrpc-integration
mkdir -m755 "$fastrpc"
git -C "$repo" archive "$fastrpc_revision:$component/fastrpc-integration" | tar -xf - -C "$fastrpc"
test "$(grep -Fxc 'version = "3.0.0"' "$fastrpc/Cargo.toml")" = 1
sed -i 's/^version = "3\.0\.0"$/version = "3.0.20"/' "$fastrpc/Cargo.toml"
for manifest in "$crate/Cargo.toml" "$speaker/Cargo.toml"; do
    test "$(grep -Fxc 'version = "3.0.19"' "$manifest")" = 1
    sed -i 's/^version = "3\.0\.19"$/version = "3.0.20"/' "$manifest"
done
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" -C "$work/archive" ukectl
printf '%s  %s\n' "$rust_archive_hash" "$archive" | sha256sum -c --strict --quiet

patch --batch --forward --fuzz=0 -d "$work/SPECS" -p0 < "$packaging/speaker-fastrpc-3.0.20-spec.patch"
printf '%s  %s\n' "$spec_hash" "$spec" | sha256sum -c --strict --quiet

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
    --define "_topdir $work" "$spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.0.20-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
