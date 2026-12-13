#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 2 ]]; then
    printf 'Usage: %s SIGNED_CONTROL_3.0.20_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

packaging=$(dirname -- "$(realpath -e -- "$0")")
repo=$(git -C "$packaging" rev-parse --show-toplevel)
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]

parent_hash=5cb3f6bdcf4bcd2f05575717733fa064a418a2b64ec0647c392cc788ac4cb5a3
parent_spec=71888069945de2d6fa86d003964614ad8ee0dc59874bd749a6a46b26d1d1f86d
parent_rust=a4d1e14c3dbddf758971c81ec837d65dd2a943841e5ab8aafca1865bd26589da
updater=19ab747f9baabe9ce6c88d5b8f0f02e4da4515f5
work=$(mktemp -d)
packed=
trap 'find "$work" -depth -delete; if [[ -n $packed ]]; then unlink "$packed"; fi' EXIT
mkdir -p "$work"/{archive,SOURCES,SPECS,SRPMS}
printf '%s  %s\n' "$parent_hash" "$parent" | sha256sum -c --strict --quiet
rpm2cpio "$parent" | (cd "$work/SOURCES"; cpio --extract --make-directories --quiet --no-absolute-filenames)
spec=$work/SPECS/uke-control.spec
mv -- "$work/SOURCES/uke-control.spec" "$spec"
archive=$work/SOURCES/ukectl-rust-startup.tar.xz
printf '%s  %s\n%s  %s\n' "$parent_spec" "$spec" "$parent_rust" "$archive" | sha256sum -c --strict --quiet
tar --same-permissions -xJf "$archive" -C "$work/archive"

crate=$work/archive/ukectl
component=components/uke-control/ukectl
paths=(
    src/bin/uke-kernel-update.rs src/kernel_update.rs src/kernel_update
    src/boot_notice.rs src/bus.rs src/install_profile.rs src/install_profile/entry.rs
    src/install_profile/platform.rs src/install_profile/stored.rs src/login.rs
    src/managed_firmware.rs src/managed_firmware/profiles.rs
    src/managed_firmware/stock.rs src/managed_firmware/video.rs
    src/rollback.rs src/service_event.rs
)
git -C "$repo" archive "$updater:$component" "${paths[@]}" | tar -xf - -C "$crate"
test "$(grep -Fxc 'mod sha256;' "$crate/src/lib.rs")" = 1
sed -i '/^mod sha256;$/a pub mod kernel_update;' "$crate/src/lib.rs"
test "$(grep -Fxc '[features]' "$crate/Cargo.toml")" = 1
sed -i '/^\[features\]$/a default = ["backend"]\nbackend = []' "$crate/Cargo.toml"
cat >> "$crate/Cargo.toml" <<'EOF'

[[bin]]
name = "uke-kernel-update"
path = "src/bin/uke-kernel-update.rs"
required-features = ["backend"]
EOF
for manifest in "$crate/Cargo.toml" "$crate/tools/speaker-runtime/Cargo.toml" "$crate/tools/fastrpc-integration/Cargo.toml"; do
    test "$(grep -Fxc 'version = "3.0.20"' "$manifest")" = 1
    sed -i 's/^version = "3\.0\.20"$/version = "3.0.21"/' "$manifest"
done
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" -C "$work/archive" ukectl
read -r archive_hash _ < <(sha256sum "$archive")
patch --batch --forward --fuzz=0 -d "$work/SPECS" -p0 < "$packaging/kernel-updater-3.0.21-spec.patch"
test "$(grep -Fc '@UPDATER_RUST_SOURCE_SHA256@' "$spec")" = 1
sed -i "s/@UPDATER_RUST_SOURCE_SHA256@/$archive_hash/" "$spec"

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' --define "_topdir $work" "$spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.0.21-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
