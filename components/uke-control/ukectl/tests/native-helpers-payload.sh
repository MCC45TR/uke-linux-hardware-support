#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

[[ $# == 7 && $EUID != 0 ]]
cargo=$(realpath -e -- "$1")
payload=$(realpath -e -- "$2")
spec=$(realpath -e -- "$3")
motion=$(realpath -e -- "$4")
selinux=$(realpath -e -- "$5")
fedora=$(realpath -e -- "$6")
version=$7

work=$(mktemp -d)
trap 'find "$work" -depth -delete' EXIT
libexec=$payload/usr/libexec
helpers=$libexec/uke-control

for file in "$helpers/motion-policy" "$helpers/selinux-kernel-abi" \
    "$helpers/super-swap/fastboot-singleboot-layout.sh" "$libexec/senemos-uke/uke-shutdown-trace"; do
    readelf -h "$file" | grep -Eq 'Machine:[[:space:]]+AArch64'
    readelf -d "$file" > "$work/linkage"
    if grep -Fq 'libstdc++' "$work/linkage"; then exit 1; fi
done

layout=$helpers/super-swap/fastboot-singleboot-layout.sh
for compatibility in early-super-policy.sh inspect-fastboot-super.sh map-fastboot-swap.sh prepare.sh select-uke-super.sh; do
    test "$layout" -ef "$helpers/super-swap/$compatibility"
done

if "$helpers/super-swap/prepare.sh" --prepare > "$work/error" 2>&1; then exit 1; fi
grep -Fx 'UKE_SUPER_SWAP_REJECTED: root required' "$work/error"
if "$libexec/senemos-uke/uke-shutdown-trace" --invalid > "$work/error" 2>&1; then exit 1; fi
grep -Fx 'The Uke shutdown trace accepts no arguments' "$work/error"
if "$helpers/motion-policy" --stage-rpm-erase > "$work/error" 2>&1; then exit 1; fi
grep -Fx 'Motion policy erase: root required' "$work/error"
test "$helpers/motion-policy" -ef "$helpers/motion-policy-erase-$version"

capacity=4294967296
truncate -s "$capacity" "$work/super.raw"
dd if="$cargo/tests/super-seed4/super-prefix.bin" of="$work/super.raw" conv=notrunc status=none
test "$(stat -c %b "$work/super.raw")" -lt 4096
"$layout" layout "$capacity" | jq -eS . > "$work/actual.json"
jq -eS . "$cargo/tests/super-seed4/layout.json" > "$work/expected.json"
cmp "$work/actual.json" "$work/expected.json"
"$helpers/super-swap/inspect-fastboot-super.sh" --image "$capacity" "$work/super.raw" | jq -eS . > "$work/actual.json"
jq -eS . "$cargo/tests/super-seed4/inspect.json" > "$work/expected.json"
cmp "$work/actual.json" "$work/expected.json"
printf 'Native installed logical swap inspector matches retained Android-tools layout and three slots.\n'

cd "$motion"
test "$(grep -Fc 'bash "$helper"' tests/motion-policy.sh)" = 6
sed 's/bash "$helper"/"$helper"/g' tests/motion-policy.sh > "$work/motion-policy.sh"
UKE_POLICY_OFFLINE_FIXTURE=1 bash "$work/motion-policy.sh" "$fedora" build/motion/selinux/uke_control_motion.cil \
    "$helpers/motion-policy" "$work/motion-policy-result"
cat "$work/motion-policy-result"

# Reuse every unit, bus, authorization, documentation, ELF-stripping and RPM
# ownership assertion from the previous Motion payload check. The old file and
# embedded erase shell comparison is replaced by the native inode/hook checks.
awk '
    /packaging\/selinux\/motion-policy\.sh usr\/libexec\/uke-control\/motion-policy/ { next }
    /^# The parsed scriptlet embeds/ { removed++; skip=1; next }
    /^bash -n.*motion-policy/ { removed++; skip=0; next }
    !skip { print }
    END { if (removed != 2 || skip) exit 1 }
' packaging/check-motion-integration.sh > "$work/check-motion-integration.sh"
bash "$work/check-motion-integration.sh" "$motion" "$payload" "$spec" "$cargo/target/release/uke-motion"

rpmspec -P "$spec" > "$work/expanded.spec"
awk -v version="$version" '
    /^%preun -n uke-control$/ { stage=1; next }
    /^%postun -n uke-control$/ { stage=2; next }
    /^%/ { stage=0 }
    stage == 1 && index($0, "/usr/libexec/uke-control/motion-policy-erase-" version " --stage-rpm-erase") { pre++ }
    stage == 2 && index($0, "/usr/libexec/.uke-control-motion-erase/policy-" version " --finish-rpm-erase") { post++ }
    /UKE_MOTION_POLICY_ERASE/ { legacy++ }
    END { if (pre != 1 || post != 1 || legacy != 0) exit 1 }
' "$work/expanded.spec"

# Keep the existing documentation and hook priority assertions. The compiler
# is linked into the native trigger, so the AWK file leaves the runtime RPM.
sed \
    -e '/^cmp .*\/selinux-kernel-abi\.sh/d' \
    -e '/^cmp .*\/compose-kernel-abi\.awk/d' \
    -e '/^bash -n .*\/selinux-kernel-abi/d' \
    -e '/^\[\[ ! -x .*compose-kernel-abi/s/! -x/! -e/' \
    "$selinux/packaging/check-selinux-integration.sh" > "$work/check-selinux-integration.sh"
bash "$work/check-selinux-integration.sh" "$selinux" "$payload" "$spec"
bash "$cargo/tests/selinux-abi-reference.sh" "$fedora" \
    "$selinux/packaging/selinux/selinux-kernel-abi.sh" "$helpers/selinux-kernel-abi"
