#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 3 ]]; then
    printf 'Usage: %s SIGNED_CONTROL_3.1.0_SRPM CHECKED_CONTROL_3.0.21_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

packaging=$(dirname -- "$(realpath -e -- "$0")")
repo=$(git -C "$packaging" rev-parse --show-toplevel)
public=$(realpath -e -- "$1")
cumulative=$(realpath -e -- "$2")
output=$(realpath -m -- "$3")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]

public_hash=44eb3cc077c290092e19893d50588ba1e97e78f62e04ca71d41035fe13f681c9
cumulative_hash=dac6415cda87a01d9a5e177dbbcd79c451f4d22030f37c4691e2ad8a947b0700
rust_hash=35351e9bae943cea7300359d082c92ee67b18a637abb147754baa82d57f633de
color=df77d015
work=$(mktemp -d)
packed=
trap 'find "$work" -depth -delete; if [[ -n $packed ]]; then unlink "$packed"; fi' EXIT
mkdir -p "$work"/{public,SOURCES,SPECS,SRPMS,archive}

printf '%s  %s\n%s  %s\n' "$public_hash" "$public" "$cumulative_hash" "$cumulative" | sha256sum -c --strict
rpm2cpio "$public" | (cd "$work/public"; cpio --extract --make-directories --quiet --no-absolute-filenames)
rpm2cpio "$cumulative" | (cd "$work/SOURCES"; cpio --extract --make-directories --quiet --no-absolute-filenames)

archive=$work/SOURCES/ukectl-rust-startup.tar.xz
spec=$work/SPECS/uke-control.spec
mv -- "$work/SOURCES/uke-control.spec" "$spec"
printf '%s  %s\n' "$rust_hash" "$archive" | sha256sum -c --strict --quiet
tar -xJf "$archive" -C "$work/archive"
tar -xJf "$work/public/ukectl-rust-startup.tar.xz" -C "$work/public"

crate=$work/archive/ukectl
# These paths are identical between the old public runtime and the cumulative
# candidate. The exact current public versions include Iris orientation.
for path in src/help.rs src/iris_record.rs tests/check-installed-cli.sh; do
    cp -a "$work/public/ukectl/$path" "$crate/$path"
done

paths=(
    src/bin/uke-o82-color-profile.rs src/o82_color.rs src/o82_color
    src/kernel_update/device.rs src/kernel_update/package.rs
    src/managed_firmware.rs src/managed_firmware/stock.rs
)
git -C "$repo" archive "$color:components/uke-control/ukectl" "${paths[@]}" | tar -xf - -C "$crate"
test "$(grep -Fxc 'pub mod kernel_update;' "$crate/src/lib.rs")" = 1
sed -i '/^pub mod kernel_update;$/a #[cfg(feature = "backend")]\npub mod o82_color;' "$crate/src/lib.rs"
cat >> "$crate/Cargo.toml" <<'EOF'

[[bin]]
name = "uke-o82-color-profile"
path = "src/bin/uke-o82-color-profile.rs"
required-features = ["backend"]
EOF
for manifest in "$crate/Cargo.toml" "$crate/tools/speaker-runtime/Cargo.toml" "$crate/tools/fastrpc-integration/Cargo.toml"; do
    test "$(grep -Fxc 'version = "3.0.21"' "$manifest")" = 1
    sed -i 's/^version = "3\.0\.21"$/version = "3.1.1"/' "$manifest"
done
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" -C "$work/archive" ukectl
read -r next_archive _ < <(sha256sum "$archive")

old_install='install -Dpm755 uke-o82-color-profile %{buildroot}%{_bindir}/uke-o82-color-profile'
new_install='install -Dpm755 %{_builddir}/ukectl/target/release/uke-o82-color-profile %{buildroot}%{_bindir}/uke-o82-color-profile'
test "$(grep -Fxc "$old_install" "$spec")" = 1
test "$(grep -Fxc './uke-o82-color-profile --self-test' "$spec")" = 1
test "$(grep -Fxc '%global uke_control_version 3.0.21' "$spec")" = 1
test "$(grep -Fc "$rust_hash" "$spec")" = 1
awk -v old="$old_install" -v new="$new_install" '
    $0 == old { print new; next }
    $0 == "./uke-o82-color-profile --self-test" {
        print
        print "native_o82=%{buildroot}%{_bindir}/uke-o82-color-profile"
        print "readelf -h \"$native_o82\" | grep -F AArch64"
        print "readelf -d \"$native_o82\" > native-o82.linkage"
        print "grep -F \"[liblcms2.so.2]\" native-o82.linkage"
        print "! grep -F libstdc++ native-o82.linkage"
        print "\"$native_o82\" --self-test"
        next
    }
    { print }
' "$spec" > "$spec.tmp"
mv -- "$spec.tmp" "$spec"
sed -i -e 's/^%global uke_control_version 3\.0\.21$/%global uke_control_version 3.1.1/' \
    -e "s/$rust_hash/$next_archive/" \
    -e '/^%changelog$/a\* Mon Nov 30 2026 Uke Linux Maintainers - 3.1.1-1\n- Preserve Iris recording orientation and use the native Rust O82 color command.\n\n* Mon Nov 30 2026 Uke Linux Maintainers - 3.1.0-1\n- Add hardware rotation and mirroring to Iris recordings.\n' \
    "$spec"

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' --define "_topdir $work" "$spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.1.1-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
