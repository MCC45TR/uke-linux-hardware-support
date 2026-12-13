#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 2 ]]; then
    printf 'Usage: %s CONTROL_3.3.3_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

packaging=$(dirname -- "$(realpath -e -- "$0")")
repo=$(git -C "$packaging" rev-parse --show-toplevel)
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]
parent_hash=706f93fae589edb1cc3ba37a4626fe54f117dca78bd1ce61f1fa3161fab19ff4
rust_hash=ff42fcf7e20b4a5aea2ecc550abef4ba9c7be3754b903d545689a26d2829b7e4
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
git -C "$repo" archive '92311920:components/uke-control/ukectl' \
    src/rpm_unit_migration.rs src/rpm_unit_migration tests/rpm-unit-migration-payload.sh \
    | tar -xf - -C "$work/archive/ukectl"
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" -C "$work/archive" ukectl
read -r new_rust_hash _ < <(sha256sum "$archive")

legacy=$work/SOURCES/legacy-speaker-motion-migrations.fixture
cat > "$legacy" <<'HEADER'
Name: legacy-speaker-motion-migrations
Version: 3.3.3
Release: 1
Summary: Legacy Uke speaker and Motion unit migrations for offline acceptance tests
License: MIT
%description
Compatibility fixture extracted from the Uke Control 3.3.3 input.
%post
HEADER
awk '
    /^# UKE_CONTROL_(SPEAKER|MOTION)_(SAVE|RESTORE|PREUN_SAVE|POSTUN_RESTORE)_BEGIN$/ {
        if (inside) exit 1
        inside=1; starts++
    }
    inside { print }
    /^# UKE_CONTROL_(SPEAKER|MOTION)_(SAVE|RESTORE|PREUN_SAVE|POSTUN_RESTORE)_END$/ {
        if (!inside) exit 1
        inside=0; ends++
    }
    END { if (inside || starts!=6 || ends!=6) exit 1 }
' "$spec" >> "$legacy"
read -r fixture_hash _ < <(sha256sum "$legacy")

test "$(grep -Fxc '%global uke_control_version 3.3.3' "$spec")" = 1
test "$(grep -Fc "$rust_hash" "$spec")" = 1
! grep -q '^Source151:' "$spec"
helper=/usr/libexec/uke-control/rpm-unit-migration
awk -v helper="$helper" -v digest="$fixture_hash" '
    /^Source150: legacy-four-unit-migrations.fixture$/ {
        print; print "Source151: legacy-speaker-motion-migrations.fixture"; source++; next
    }
    /^# UKE_CONTROL_(SPEAKER|MOTION)_RESTORE_END$/ {
        if (!skip) exit 1
        skip=0; end++; print; next
    }
    skip { next }
    /^# UKE_CONTROL_(SPEAKER|MOTION)_RESTORE_BEGIN$/ {
        split($2, parts, "_")
        print; print helper " restore " tolower(parts[3])
        restore++; skip=1; next
    }
    /^# UKE_CONTROL_(SPEAKER|MOTION)_(SAVE|PREUN_SAVE|POSTUN_RESTORE)_BEGIN$/ {
        split($2, parts, "_")
        profile=tolower(parts[3])
        print
        print "if [ -x " helper " ] && " helper " supports " profile " >/dev/null 2>&1; then"
        if (parts[4] == "SAVE") print "    " helper " save " profile
        else if (parts[4] == "PREUN") print "    " helper " save-upgrade " profile " \"$1\""
        else print "    " helper " restore-upgrade " profile " \"$1\""
        print "    exit $?"
        print "fi"
        fallback++; next
    }
    /^bash tests\/motion-lifecycle.sh %\{_specdir\}\/uke-control.spec$/ {
        print "echo " digest " \"%{SOURCE151}\" | sha256sum -c --strict"
        print "bash tests/motion-lifecycle.sh --data-only \"%{SOURCE151}\""
        motion++; next
    }
    /^bash %\{_builddir\}\/uke-control-speaker-overlay\/tests\/speaker-state.sh %\{_specdir\}\/uke-control.spec$/ {
        sub(/%\{_specdir\}\/uke-control.spec$/, "\"%{SOURCE151}\"")
        print; speaker++; next
    }
    { print }
    END { if (skip || source!=1 || restore!=2 || end!=2 || fallback!=4 || motion!=1 || speaker!=1) exit 1 }
' "$spec" > "$spec.tmp"
mv -- "$spec.tmp" "$spec"
sed -i -e 's/^%global uke_control_version 3\.3\.3$/%global uke_control_version 3.3.4/' \
    -e "s/$rust_hash/$new_rust_hash/" \
    -e '/^%changelog$/a\* Wed Dec 02 2026 Uke Linux Maintainers - 3.3.4-1\n- Preserve Speaker and Motion service state with the native RPM helper.\n' \
    "$spec"

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' --define "_topdir $work" "$spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.3.4-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
