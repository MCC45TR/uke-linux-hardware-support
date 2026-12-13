#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 2 ]]; then
    printf 'Usage: %s CONTROL_3.3.2_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

packaging=$(dirname -- "$(realpath -e -- "$0")")
repo=$(git -C "$packaging" rev-parse --show-toplevel)
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]
parent_hash=088a455929afd4aa2e5749231b31619f7e6ed064a53e675e0eba080b66b38de0
rust_hash=8cf0e9fa1e7ab83260580c215f7c8cd03fc2344e8edc86a39c7acf3d40965289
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
git -C "$repo" archive '6042c99f:components/uke-control/ukectl' \
    src/rpm_unit_migration.rs src/rpm_unit_migration | tar -xf - -C "$crate"
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" -C "$work/archive" ukectl
read -r new_rust_hash _ < <(sha256sum "$archive")

test "$(grep -Fxc '%global uke_control_version 3.3.2' "$spec")" = 1
test "$(grep -Fc "$rust_hash" "$spec")" = 1
helper=/usr/libexec/uke-control/rpm-unit-migration
awk -v helper="$helper" '
    /^# UKE_CONTROL_POGO_RESTORE_END$/ {
        if (!restoring) exit 1
        restoring=0; end++; print; next
    }
    restoring { next }
    /^# UKE_CONTROL_POGO_RESTORE_BEGIN$/ {
        print; print helper " restore pogo"
        restoring=1; restore++; next
    }
    /^# UKE_CONTROL_POGO_(SAVE|PREUN_SAVE|POSTUN_RESTORE)_BEGIN$/ {
        print
        print "if [ -x " helper " ] && " helper " supports pogo >/dev/null 2>&1; then"
        if ($0 == "# UKE_CONTROL_POGO_SAVE_BEGIN") print "    " helper " save pogo"
        else if ($0 == "# UKE_CONTROL_POGO_PREUN_SAVE_BEGIN") print "    " helper " save-upgrade pogo \"$1\""
        else print "    " helper " restore-upgrade pogo \"$1\""
        print "    exit $?"
        print "fi"
        fallback++; next
    }
    coldplug {
        if ($0 == "fi") { coldplug=0; completed++ }
        next
    }
    /^# Coldplug supplies already present when the package installs their systemd aliases\.$/ {
        print
        print helper " coldplug power-supplies || :"
        coldplug=1; coldplug_added++; next
    }
    { print }
    END { if (restoring || coldplug || restore!=1 || end!=1 || fallback!=3 || coldplug_added!=1 || completed!=1) exit 1 }
' "$spec" > "$spec.tmp"
mv -- "$spec.tmp" "$spec"
sed -i -e 's/^%global uke_control_version 3\.3\.2$/%global uke_control_version 3.3.3/' \
    -e "s/$rust_hash/$new_rust_hash/" \
    -e '/^%changelog$/a\* Wed Dec 02 2026 Uke Linux Maintainers - 3.3.3-1\n- Use Rust for Pogo service preferences and power supply coldplug during upgrades.\n' \
    "$spec"

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' --define "_topdir $work" "$spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.3.3-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
