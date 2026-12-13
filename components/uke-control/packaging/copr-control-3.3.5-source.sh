#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 2 ]]; then
    printf 'Usage: %s CONTROL_3.3.4_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

packaging=$(dirname -- "$(realpath -e -- "$0")")
repo=$(git -C "$packaging" rev-parse --show-toplevel)
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]
parent_hash=a72f6f0611a51579de1e726cdcf387c3f8eacb2716dc54882d12446dc9c4ef31
rust_hash=c474bc5352e3ac4bd94267f6b8e185994ca9095f21d8e565c64275dcd2831378
work=$(mktemp -d)
packed=
trap 'find "$work" -depth -delete; if [[ -n $packed ]]; then unlink "$packed"; fi' EXIT
mkdir -p "$work"/{SOURCES,SPECS,SRPMS,archive}
printf '%s  %s\n' "$parent_hash" "$parent" | sha256sum -c --strict
rpm2cpio "$parent" | (cd "$work/SOURCES"; cpio -idm --quiet --no-absolute-filenames)
archive=$work/SOURCES/ukectl-rust-startup.tar.xz
spec=$work/SPECS/uke-control.spec
mv -- "$work/SOURCES/uke-control.spec" "$spec"
printf '%s  %s\n' "$rust_hash" "$archive" | sha256sum -c --strict --quiet
tar -xJf "$archive" -C "$work/archive"
git -C "$repo" archive '1efd770d:components/uke-control/ukectl' \
    src/rpm_unit_migration.rs src/rpm_unit_migration tests/rpm-unit-migration-payload.sh \
    | tar -xf - -C "$work/archive/ukectl"
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" -C "$work/archive" ukectl
read -r new_rust_hash _ < <(sha256sum "$archive")

test "$(grep -Fxc '%global uke_control_version 3.3.4' "$spec")" = 1
test "$(grep -Fc "$rust_hash" "$spec")" = 1
awk -v helper=/usr/libexec/uke-control/rpm-unit-migration '
    function fallback(profile) {
        print "if [ -x " helper " ] && " helper " supports " profile " >/dev/null 2>&1; then"
        print "    " helper " save " profile
        print "    exit $?"
        print "fi"
    }
    skip == "nfc" {
        if ($0 == "fi") { skip=""; nfc_end++ }
        next
    }
    skip == "transfer" {
        if ($0 == "# UKE_CONTROL_TRANSFER_RESTORE_END") { skip=""; transfer_end++; print }
        next
    }
    legacy_end && $0 == ") || exit 1" {
        print "# " legacy_end "_END"
        print
        legacy_end=""; skip=""; pair_end++; next
    }
    skip { next }
    /^# UKE_CONTROL_NFC_RULE_RELOAD$/ {
        print; print helper " coldplug nfc-rules || :"
        skip="nfc"; nfc++; next
    }
    /^# UKE_CONTROL_TRANSFER_RESTORE_BEGIN$/ {
        print; print helper " restore transfer"
        skip="transfer"; transfer_restore++; next
    }
    /^# UKE_CONTROL_TRANSFER_SAVE_BEGIN$/ {
        print; fallback("transfer")
        transfer_save++; next
    }
    /^old=uke-(bluetooth|touchscreen); new=uke-boot-integration(-touch)?; unit=uke-(bluetooth-address|touchscreen)[.]service; phase=(save|restore)$/ {
        if (legacy_end) exit 1
        profile=($0 ~ /^old=uke-bluetooth;/ ? "legacy-bluetooth" : "legacy-touchscreen")
        phase=($0 ~ /phase=save$/ ? "save" : "restore")
        if (seen[profile, phase]++) exit 1
        marker=(profile=="legacy-bluetooth" ? "LEGACY_BLUETOOTH" : "LEGACY_TOUCHSCREEN")
        legacy_end="UKE_CONTROL_" marker "_" toupper(phase)
        print "# " legacy_end "_BEGIN"
        if (phase == "save") { fallback(profile); print }
        else { print helper " restore " profile; skip="pair" }
        next
    }
    { print }
    END { if (skip || legacy_end || nfc!=1 || nfc_end!=1 || transfer_restore!=1 || transfer_end!=1 || transfer_save!=1 || length(seen)!=4 || pair_end!=4) exit 1 }
' "$spec" > "$spec.tmp"
mv -- "$spec.tmp" "$spec"
sed -i -e 's/^%global uke_control_version 3\.3\.4$/%global uke_control_version 3.3.5/' \
    -e "s/$rust_hash/$new_rust_hash/" \
    -e '/^%changelog$/a\* Wed Dec 02 2026 Uke Linux Maintainers - 3.3.5-1\n- Preserve earlier package ownership choices in Rust and refresh scoped NFC and sensor rules.\n' \
    "$spec"

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' --define "_topdir $work" "$spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.3.5-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
