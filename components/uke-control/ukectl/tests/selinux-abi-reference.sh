#!/usr/bin/bash
# SPDX-License-Identifier: GPL-2.0-or-later
set -Eeuo pipefail
export LC_ALL=C
umask 077

[[ $# == 3 && $EUID != 0 ]]
fedora=$(realpath -e -- "$1")
legacy=$(realpath -e -- "$2")
native=$(realpath -e -- "$3")
work=$(mktemp -d)
trap 'find "$work" -depth -delete' EXIT

for variant in legacy native; do
    root=$work/$variant
    mkdir "$root"
    rpm2cpio "$fedora" | (cd "$root"; cpio -idm --quiet --no-absolute-filenames --no-preserve-owner './etc/selinux/*' './var/lib/selinux/*')
    test -z "$(find "$root" -type l -print -quit)"
    printf '%s\n' 'module-store = direct' 'policy-version = 35' 'expand-check = 1' > "$root/etc/selinux/semanage.conf"
done

check_policy() {
    local variant=$1 name=$2 root=$work/$1
    local store=$root/var/lib/selinux/targeted/active
    checkpolicy -b -M -C -o "$work/$variant-$name.cil" "$store/policy.kern"
    semodule -n -p "$root" -s targeted --list-modules=full > "$work/$variant-$name.list"
    (cd "$store/modules/100"; find . -name hll -type f -print0 | sort -z | xargs -0 sha256sum) > "$work/$variant-$name.sha256"
}

check_policy legacy original
check_policy native original
for phase in capture stage finish; do
    bash "$legacy" --root "$work/legacy" --profile targeted "$phase"
    "$native" --root "$work/native" --profile targeted "$phase"
    if [[ $phase == capture ]]; then
        compare=run/uke-selinux-migration/targeted.before.35
        cmp "$work/legacy/$compare" "$work/native/$compare"
        test "$(stat -c %a "$work/native/$compare")" = 600
    else
        check_policy legacy "$phase"
        check_policy native "$phase"
        cmp "$work/legacy-$phase.cil" "$work/native-$phase.cil"
        cmp "$work/legacy-$phase.list" "$work/native-$phase.list"
        cmp "$work/native-original.sha256" "$work/native-$phase.sha256"
    fi
done

"$native" --root "$work/native" clean
test ! -e "$work/native/run/uke-selinux-migration"
mkdir "$work/foreign"
printf '%s\n' '(type uke_kernel_compat_foreign_fixture_t)' > "$work/foreign/uke_kernel_compat.cil"
semodule -n -p "$work/native" -s targeted -X 500 -i "$work/foreign/uke_kernel_compat.cil"
check_policy native foreign
if "$native" --root "$work/native" --profile targeted stage > "$work/foreign-diagnostic" 2>&1; then
    exit 1
fi
grep -Fq 'conflicting SELinux ABI module priority' "$work/foreign-diagnostic"
check_policy native refused
for suffix in cil list sha256; do
    cmp "$work/native-foreign.$suffix" "$work/native-refused.$suffix"
done
printf 'Native SELinux ABI capture, stage, finish and clean match the original offline store; foreign priority preserved.\n'
