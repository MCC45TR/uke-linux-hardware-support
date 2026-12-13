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

parent_spec_hash=547f7b255efbfae42f3be6a1f56ca723f059502e06ecaa7ee7372e545f8a06ff
rust_archive_hash=883376076b6f3229ec1eb925103f1d6553340e495c751fd567b5202f490c0af2
spec_hash=42539ab156ae3959e1bfbfccaa4a57aae591113e4168e1a8097c2537862a7357
source_revision=33056a12bea71344c2bef569d0e0784885757fcf
work=$(mktemp -d)
packed=
trap 'find "$work" -depth -delete; if [[ -n $packed ]]; then unlink "$packed"; fi' EXIT
mkdir -p "$work"/{archive,SOURCES,SPECS,SRPMS}
bash "$packaging/copr-control-3.0.18-source.sh" "$parent" "$maintenance" "$work/parent.src.rpm"
rpm2cpio "$work/parent.src.rpm" | (cd "$work/SOURCES"; cpio --extract --make-directories --quiet --no-absolute-filenames)
spec=$work/SPECS/uke-control.spec
mv -- "$work/SOURCES/uke-control.spec" "$spec"
printf '%s  %s\n' "$parent_spec_hash" "$spec" | sha256sum -c --strict --quiet

archive=$work/SOURCES/ukectl-rust-startup.tar.xz
tar --same-permissions -xJf "$archive" -C "$work/archive"
crate=$work/archive/ukectl
mkdir -m755 "$crate/src/pogo_auth"
for path in build.rs src/pogo_auth.rs src/pogo_auth/{entry,bridge,protocol,runtime,tee}.rs \
    src/bin/{uke-pogo-auth,uke-speaker-discovery}.rs src/{managed_firmware,pogo_desktop}.rs; do
    git -C "$repo" show "$source_revision:components/uke-control/ukectl/$path" > "$crate/$path"
    chmod 644 "$crate/$path"
done
git -C "$repo" show "$source_revision:components/uke-control/packaging/build-pogo-auth-mink.sh" > "$crate/build-pogo-auth-mink.sh"
chmod 644 "$crate/build-pogo-auth-mink.sh"
for manifest in "$crate/Cargo.toml" "$crate/tools/speaker-runtime/Cargo.toml"; do
    test "$(grep -Fxc 'version = "3.0.18"' "$manifest")" = 1
    sed -i 's/^version = "3\.0\.18"$/version = "3.0.19"/' "$manifest"
done
cat >> "$crate/Cargo.toml" <<'CARGO'

[features]
pogo-auth-runtime = []

[[bin]]
name = "uke-pogo-auth"
path = "src/bin/uke-pogo-auth.rs"
required-features = ["pogo-auth-runtime"]
CARGO
test "$(grep -Fxc 'pub mod managed_firmware;' "$crate/src/lib.rs")" = 1
sed -i '/^pub mod managed_firmware;$/a #[cfg(any(test, feature = "pogo-auth-runtime"))]\npub mod pogo_auth;' "$crate/src/lib.rs"
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" -C "$work/archive" ukectl
printf '%s  %s\n' "$rust_archive_hash" "$archive" | sha256sum -c --strict --quiet

patch --batch --forward --fuzz=0 -d "$work/SPECS" -p0 < "$packaging/pogo-speaker-3.0.19-spec.patch"
printf '%s  %s\n' "$spec_hash" "$spec" | sha256sum -c --strict --quiet

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
    --define "_topdir $work" "$spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.0.19-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
