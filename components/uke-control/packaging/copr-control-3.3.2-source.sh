#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 2 ]]; then
    printf 'Usage: %s SIGNED_CONTROL_3.3.1_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

packaging=$(dirname -- "$(realpath -e -- "$0")")
repo=$(git -C "$packaging" rev-parse --show-toplevel)
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]
parent_hash=40ea718ed3bfb70e28ca51bc286a686a10bcfc63f71f0a604c1ce2dcf543f2e9
rust_hash=37e76819ee41c6570c268c4ed052b1b2bc7b23179addcc7a2fa524ebc4e3d67f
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
crate=$work/archive/ukectl
git -C "$repo" archive '481058eb:components/uke-control/ukectl' \
    src/bin/uke-rpm-unit-migration.rs src/rpm_unit_migration.rs src/rpm_unit_migration \
    | tar -xf - -C "$crate"
install -m644 "$packaging/../ukectl/tests/rpm-unit-migration-payload.sh" "$crate/tests/"
grep -Fxq 'pub mod roots;' "$crate/src/lib.rs"
! grep -Fxq 'pub mod rpm_unit_migration;' "$crate/src/lib.rs"
sed -i '/^pub mod roots;$/a #[cfg(feature = "backend")]\npub mod rpm_unit_migration;' "$crate/src/lib.rs"
cat >> "$crate/Cargo.toml" <<'MANIFEST'

[[bin]]
name = "uke-rpm-unit-migration"
path = "src/bin/uke-rpm-unit-migration.rs"
required-features = ["backend"]
MANIFEST
# The preserved OS4 preparation sets the generated crate versions from the RPM version.
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" -C "$work/archive" ukectl
read -r new_rust_hash _ < <(sha256sum "$archive")

# Retain the exact former scriptlets for the supported first-upgrade fixtures.
legacy=$work/SOURCES/legacy-four-unit-migrations.fixture
cat > "$legacy" <<'HEADER'
Name: legacy-four-unit-migrations
Version: 3.3.1
Release: 1
Summary: Legacy Uke unit migrations for offline acceptance tests
License: MIT
%description
Compatibility fixture extracted from the signed Uke Control 3.3.1 input.
%post
HEADER
awk '
    /^# UKE_CONTROL_(SSC|ADAPTIVE|BATTERY|CHARGE)_(SAVE|RESTORE)_BEGIN$/ {
        if (inside) exit 1
        inside=1; starts++
    }
    inside { print }
    /^# UKE_CONTROL_(SSC|ADAPTIVE|BATTERY|CHARGE)_(SAVE|RESTORE)_END$/ {
        if (!inside) exit 1
        inside=0; ends++
    }
    END { if (inside || starts!=8 || ends!=8) exit 1 }
' "$spec" >> "$legacy"
read -r fixture_hash _ < <(sha256sum "$legacy")

test "$(grep -Fxc '%global uke_control_version 3.3.1' "$spec")" = 1
test "$(grep -Fc "$rust_hash" "$spec")" = 1
! grep -q '^Source150:' "$spec"
helper=/usr/libexec/uke-control/rpm-unit-migration
awk -v helper="$helper" -v digest="$fixture_hash" '
    /^Source149: uke-control-os4-stock-firmware.patch$/ {
        print; print "Source150: legacy-four-unit-migrations.fixture"; source++; next
    }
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
    /^bash .*\/(ssc|adaptive|battery)-unit-state-test\.sh %\{_specdir\}\/uke-control.spec$/ ||
    /^bash .*\/tests\/charge-unit-state\.sh %\{_specdir\}\/uke-control.spec$/ {
        if (++legacy==1) print "echo " digest " \"%{SOURCE150}\" | sha256sum -c --strict"
        sub(/%\{_specdir\}\/uke-control.spec$/, "\"%{SOURCE150}\"")
        print; next
    }
    /^[[:space:]]+%\{_builddir\}\/uke-control-motion\/uke-control %\{_builddir\}\/uke-control-selinux-integration %\{SOURCE65\} %\{version\}$/ {
        print
        print "bash %{_builddir}/ukectl/tests/rpm-unit-migration-payload.sh %{_builddir}/ukectl %{buildroot} %{_specdir}/uke-control.spec"
        check++; next
    }
    { print }
    END { if (skip || source!=1 || restore!=4 || end!=4 || save!=4 || install!=1 || files!=1 || check!=1 || legacy!=4) exit 1 }
' "$spec" > "$spec.tmp"
mv -- "$spec.tmp" "$spec"
sed -i -e 's/^%global uke_control_version 3\.3\.1$/%global uke_control_version 3.3.2/' \
    -e "s/$rust_hash/$new_rust_hash/" \
    -e '/^%changelog$/a\* Wed Dec 02 2026 Uke Linux Maintainers - 3.3.2-1\n- Restore SSC, display, battery, and charge service preferences in Rust.\n' \
    "$spec"

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' --define "_topdir $work" "$spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.3.2-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
