#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 2 ]]; then
    printf 'Usage: %s CONTROL_3.1.6_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

packaging=$(dirname -- "$(realpath -e -- "$0")")
repo=$(git -C "$packaging" rev-parse --show-toplevel)
previous=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]

previous_hash=4b06d1215c3f74943c1bc7b0edf2da0b6c894abbcf43e1c94041f8c4480ce5c6
rust_hash=e888bc33543ae54628b1f81d2a67c8cd4861fc3e5c5862aee716bf4f0192509c
migration=db79063f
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
git -C "$repo" archive "$migration:components/uke-control/ukectl" \
    src/bin/uke-rpm-unit-migration.rs src/rpm_unit_migration.rs src/rpm_unit_migration \
    | tar -xf - -C "$crate"
grep -Fxq 'pub mod roots;' "$crate/src/lib.rs"
sed -i '/^pub mod roots;$/a #[cfg(feature = "backend")]\npub mod rpm_unit_migration;' "$crate/src/lib.rs"
cat >> "$crate/Cargo.toml" <<'MANIFEST'

[[bin]]
name = "uke-rpm-unit-migration"
path = "src/bin/uke-rpm-unit-migration.rs"
required-features = ["backend"]
MANIFEST
for manifest in "$crate/Cargo.toml" "$crate/tools/speaker-runtime/Cargo.toml" "$crate/tools/fastrpc-integration/Cargo.toml"; do
    test "$(grep -Fxc 'version = "3.1.6"' "$manifest")" = 1
    sed -i 's/^version = "3\.1\.6"$/version = "3.1.7"/' "$manifest"
done
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" -C "$work/archive" ukectl
read -r next_rust_hash _ < <(sha256sum "$archive")

test "$(grep -Fxc '%global uke_control_version 3.1.6' "$spec")" = 1
test "$(grep -Fc "$rust_hash" "$spec")" = 1
helper=/usr/libexec/uke-control/rpm-unit-migration
awk -v helper="$helper" '
    /^# UKE_CONTROL_(SSC|ADAPTIVE|BATTERY|CHARGE)_RESTORE_END$/ {
        if (!skip) exit 1
        skip=0; end++; print; next
    }
    skip { next }
    /^# UKE_CONTROL_(SSC|ADAPTIVE|BATTERY|CHARGE)_RESTORE_BEGIN$/ {
        split($2, parts, "_")
        print; print helper " restore " tolower(parts[3])
        restore++; skip=1; next
    }
    /^# UKE_CONTROL_(SSC|ADAPTIVE|BATTERY|CHARGE)_SAVE_BEGIN$/ {
        split($2, parts, "_")
        print
        print "if [ -x " helper " ]; then"
        print "    " helper " save " tolower(parts[3]) " \"$1\""
        print "    exit $?"
        print "fi"
        save++; next
    }
    /^install -Dm755 .*uke-selinux-kernel-abi/ {
        print "install -Dm755 %{_builddir}/ukectl/target/release/uke-rpm-unit-migration %{buildroot}" helper
        install++
    }
    /^\/usr\/libexec\/uke-control\/selinux-kernel-abi$/ { print helper; files++ }
    /^[[:space:]]+%\{_builddir\}\/uke-control-motion\/uke-control %\{_builddir\}\/uke-control-selinux-integration %\{SOURCE65\} %\{version\}$/ {
        print
        print "("
        print "cd %{_builddir}/ukectl"
        print "cargo test --offline --release rpm_unit_migration"
        print "helper=%{buildroot}" helper
        print "readelf -h \"$helper\" | grep -F AArch64"
        print "readelf -d \"$helper\" > rpm-unit-migration-linkage.txt"
        print "if grep -F libstdc++ rpm-unit-migration-linkage.txt; then exit 1; fi"
        print "status=0"
        print "\"$helper\" restore ssc > rpm-unit-migration-refusal.txt 2>&1 || status=$?"
        print "test \"$status\" -eq 1"
        print "grep -Fx '\''Uke Control service migration: This setting requires root; use sudo uke-control'\'' rpm-unit-migration-refusal.txt"
        print ")"
        check++; next
    }
    { print }
    END { if (skip || restore!=4 || end!=4 || save!=4 || install!=1 || files!=1 || check!=1) exit 1 }
' "$spec" > "$spec.tmp"
mv -- "$spec.tmp" "$spec"
sed -i -e 's/^%global uke_control_version 3\.1\.6$/%global uke_control_version 3.1.7/' \
    -e "s/$rust_hash/$next_rust_hash/" \
    -e '/^%changelog$/a\* Mon Nov 30 2026 Uke Linux Maintainers - 3.1.7-1\n- Preserve SSC, display, battery and charge unit preferences with the native transaction helper.\n' \
    "$spec"

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' --define "_topdir $work" "$spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.1.7-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
