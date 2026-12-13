#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 2 ]]; then
    printf 'Usage: %s CONTROL_3.1.4_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

packaging=$(dirname -- "$(realpath -e -- "$0")")
repo=$(git -C "$packaging" rev-parse --show-toplevel)
previous=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]

previous_hash=08338093deab9e2a03d087f799fdda57fe0d541449c12eaee97009c96039d52e
rust_hash=169cc926c9396054f97bace0431a1551abb61e789ec48b559c9e58de44ffa68e
usb=3ab8ddcea2f4a7bd29a13bc7b215aaf28deb5e9a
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
git -C "$repo" archive "$usb:components/uke-control/ukectl" \
    src/bin/uke-usb-network.rs src/usb_gadget.rs src/usb_gadget src/usb_inhibit.rs \
    | tar -xf - -C "$crate"
grep -Fqx 'mod usb_inhibit;' "$crate/src/lib.rs"
sed -i '/^mod usb_inhibit;$/a #[cfg(feature = "backend")]\npub mod usb_gadget;' "$crate/src/lib.rs"
cat >> "$crate/Cargo.toml" <<'EOF'

[[bin]]
name = "uke-usb-network"
path = "src/bin/uke-usb-network.rs"
required-features = ["backend"]
EOF
for manifest in "$crate/Cargo.toml" "$crate/tools/speaker-runtime/Cargo.toml" "$crate/tools/fastrpc-integration/Cargo.toml"; do
    test "$(grep -Fxc 'version = "3.1.4"' "$manifest")" = 1
    sed -i 's/^version = "3\.1\.4"$/version = "3.1.5"/' "$manifest"
done
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" -C "$work/archive" ukectl
read -r next_rust_hash _ < <(sha256sum "$archive")

test "$(grep -Fxc '%global uke_control_version 3.1.4' "$spec")" = 1
test "$(grep -Fc "$rust_hash" "$spec")" = 1
test "$(grep -Fxc 'install -Dm755 src/uke-usb-network.sh %{buildroot}/usr/libexec/senemos-uke/uke-usb-network' "$spec")" = 1
test "$(grep -Fxc '# UKE_USB_RECOVERY31_CHECK_END' "$spec")" = 1
test "$(grep -Fxc 'bash %{SOURCE140} "$PWD/src/uke-usb-network.sh"' "$spec")" = 1

awk '
    /^install -Dm755 src\/uke-usb-network.sh / {
        sub(/src\/uke-usb-network\.sh/, "%{_builddir}/ukectl/target/release/uke-usb-network")
    }
    /^# UKE_USB_RECOVERY31_CHECK_END$/ {
        print "("
        print "usb=%{buildroot}/usr/libexec/senemos-uke/uke-usb-network"
        print "readelf -h \"$usb\" | grep -F AArch64"
        print "readelf -d \"$usb\" > native-usb-gadget-linkage.txt"
        print "if grep -F libstdc++ native-usb-gadget-linkage.txt; then exit 1; fi"
        print "test \"$(id -u)\" != 0"
        print "status=0"
        print "\"$usb\" recovery-sync > native-usb-gadget-refusal.txt 2>&1 || status=$?"
        print "test \"$status\" = 1"
        print "grep -Fx \"USB gadget management requires root\" native-usb-gadget-refusal.txt"
        print "printf '\''Native installed USB gadget preserves the existing privileged command path.\\n'\''"
        print ")"
    }
    { print }
' "$spec" > "$spec.tmp"
mv -- "$spec.tmp" "$spec"
sed -i -e 's/^%global uke_control_version 3\.1\.4$/%global uke_control_version 3.1.5/' \
    -e "s/$rust_hash/$next_rust_hash/" \
    -e '/^%changelog$/a\* Mon Nov 30 2026 Uke Linux Maintainers - 3.1.5-1\n- Run the USB gadget and recovery policy through the native Rust helper.\n' \
    "$spec"

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' --define "_topdir $work" "$spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.1.5-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
