#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 3 ]]; then
    printf 'Usage: %s CONTROL_3.1.3_SRPM VERIFIED_SUPER_FIXTURES_DIR OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

packaging=$(dirname -- "$(realpath -e -- "$0")")
repo=$(git -C "$packaging" rev-parse --show-toplevel)
previous=$(realpath -e -- "$1")
fixtures=$(realpath -e -- "$2")
output=$(realpath -m -- "$3")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]

previous_hash=819090273a981e119e4d9bb729c69d6c7ebc5755f06dd970aa4a14b2d87ad15c
rust_hash=8f19b1fa7209ef423e64fa9ec3fdd0f641141277b704e7c8f99f449e5c789535
payload_test_hash=62d2ecec18746195c8ac9dd9bd39cf4b339b227baf5114fdc4edd6359c1cd066
helpers=7973f0a01e1b6f8f6bd56c867fe867dcbe473ed3
work=$(mktemp -d)
packed=
trap 'find "$work" -depth -delete; if [[ -n $packed ]]; then unlink "$packed"; fi' EXIT
mkdir -p "$work"/{SOURCES,SPECS,SRPMS,archive}

printf '%s  %s\n' "$previous_hash" "$previous" | sha256sum -c --strict
(
    cd "$fixtures"
    sha256sum --check --strict <<'FIXTURES'
1492b5d58cd493cad22dd37bd3de70409be271e5a62d10c5e3f8444939eb14eb  super-prefix.bin
1201285550236b12ff4b70f2c18aa7100110c9c300b7cefd13eeca1085c15722  inspect.json
7115e033970a08db4c5866bbe8904feb656289eb52fcb481f58d5e2f9e13a753  layout.json
FIXTURES
)
rpm2cpio "$previous" | (cd "$work/SOURCES"; cpio --extract --make-directories --quiet --no-absolute-filenames)
archive=$work/SOURCES/ukectl-rust-startup.tar.xz
spec=$work/SPECS/uke-control.spec
mv -- "$work/SOURCES/uke-control.spec" "$spec"
printf '%s  %s\n' "$rust_hash" "$archive" | sha256sum -c --strict --quiet
tar -xJf "$archive" -C "$work/archive"
crate=$work/archive/ukectl

git -C "$repo" archive "$helpers:components/uke-control/ukectl" \
    src/bin/uke-super-swap.rs src/super_swap.rs src/super_swap \
    src/managed_firmware/logical.rs \
    src/bin/uke-motion-policy.rs src/bin/uke-motion-policy \
    src/bin/uke-shutdown-trace.rs src/bin/uke-selinux-kernel-abi.rs src/selinux_abi.rs src/selinux_abi \
    tests/selinux-abi-reference.sh \
    | tar -xf - -C "$crate"
payload_test=$packaging/../ukectl/tests/native-helpers-payload.sh
printf '%s  %s\n' "$payload_test_hash" "$payload_test" | sha256sum -c --strict --quiet
install -m644 "$payload_test" "$crate/tests/native-helpers-payload.sh"
mkdir "$crate/tests/super-seed4"
for name in super-prefix.bin inspect.json layout.json; do
    install -m644 "$fixtures/$name" "$crate/tests/super-seed4/$name"
done

# Carry the exact package-only binaries and options already present in the
# combined manifest. The new entries come from the component manifest.
component_manifest=$work/component-manifest
git -C "$repo" show "$helpers:components/uke-control/ukectl/Cargo.toml" > "$component_manifest"
awk '
    /^\[\[bin\]\]/ { entry=$0 "\n"; next }
    /^name = "uke-(super-swap|selinux-kernel-abi)"$/ { emit=1; print ""; printf "%s", entry }
    emit { print }
    emit && /^$/ { emit=0; count++ }
    END { if (count != 2) exit 1 }
' "$component_manifest" >> "$crate/Cargo.toml"
grep -Fqx 'license = "MIT AND Apache-2.0 AND GPL-3.0-or-later"' "$crate/Cargo.toml"
sed -i 's/^license = "MIT AND Apache-2.0 AND GPL-3.0-or-later"$/license = "MIT AND Apache-2.0 AND GPL-3.0-or-later AND GPL-2.0-or-later"/' "$crate/Cargo.toml"
grep -Fqx 'pub mod install_profile;' "$crate/src/lib.rs"
grep -Fqx 'mod sensor_proxy;' "$crate/src/lib.rs"
sed -i \
    -e '/^pub mod install_profile;$/a #[cfg(feature = "backend")]\npub mod super_swap;' \
    -e '/^mod sensor_proxy;$/a #[cfg(feature = "backend")]\npub mod selinux_abi;' \
    "$crate/src/lib.rs"
grep -Fqx 'mod logical;' "$crate/src/managed_firmware.rs"
sed -i 's/^mod logical;$/pub(crate) mod logical;/' "$crate/src/managed_firmware.rs"
for manifest in "$crate/Cargo.toml" "$crate/tools/speaker-runtime/Cargo.toml" "$crate/tools/fastrpc-integration/Cargo.toml"; do
    test "$(grep -Fxc 'version = "3.1.3"' "$manifest")" = 1
    sed -i 's/^version = "3\.1\.3"$/version = "3.1.4"/' "$manifest"
done
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" -C "$work/archive" ukectl
read -r next_rust_hash _ < <(sha256sum "$archive")

test "$(grep -Fxc '%global uke_control_version 3.1.3' "$spec")" = 1
test "$(grep -Fc "$rust_hash" "$spec")" = 1
test "$(grep -Fxc '# UKE_CONTROL_MOTION_POLICY_ERASE_BEGIN' "$spec")" = 1
test "$(grep -Fxc '# UKE_CONTROL_MOTION_POLICY_ERASE_END' "$spec")" = 1
test "$(grep -Fxc '%preun -n uke-control' "$spec")" = 1

awk '
    /^install -Dm755 .*\/motion-policy\.sh" .*\/motion-policy$/ {
        print "install -Dm755 %{_builddir}/ukectl/target/release/uke-motion-policy %{buildroot}/usr/libexec/uke-control/motion-policy"
        print "ln %{buildroot}/usr/libexec/uke-control/motion-policy %{buildroot}/usr/libexec/uke-control/motion-policy-erase-%{version}"
        motion++
        next
    }
    /^install -Dm755 .*\/prepare\.sh" .*\/super-swap\/prepare\.sh$/ {
        print "install -Dm755 %{_builddir}/ukectl/target/release/uke-super-swap %{buildroot}/usr/libexec/uke-control/super-swap/fastboot-singleboot-layout.sh"
        print "for compatibility in early-super-policy.sh inspect-fastboot-super.sh map-fastboot-swap.sh prepare.sh select-uke-super.sh;do"
        print "    ln %{buildroot}/usr/libexec/uke-control/super-swap/fastboot-singleboot-layout.sh %{buildroot}/usr/libexec/uke-control/super-swap/\"$compatibility\""
        print "done"
        swap++
        next
    }
    /^for file in .*overlay\/runtime\/.*\/super-swap\/;done$/ { legacy_swap++; next }
    /^install -Dm755 src\/shutdown-trace\.sh / {
        sub(/src\/shutdown-trace\.sh/, "%{_builddir}/ukectl/target/release/uke-shutdown-trace")
        shutdown++
    }
    /^install -Dm755 .*\/selinux-kernel-abi\.sh" .*\/selinux-kernel-abi$/ {
        print "install -Dm755 %{_builddir}/ukectl/target/release/uke-selinux-kernel-abi %{buildroot}/usr/libexec/uke-control/selinux-kernel-abi"
        selinux++
        next
    }
    /^install -Dm644 .*\/compose-kernel-abi\.awk" .*\/compose-kernel-abi\.awk$/ { awk_runtime++; next }
    /^for file in %\{_builddir\}\/uke-control-super-swap\/runtime\/\*\.sh;do$/ { skip_swap=1; swap_check++; next }
    skip_swap && /^done$/ { skip_swap=0; next }
    skip_swap { next }
    /^UKE_POLICY_OFFLINE_FIXTURE=1 bash tests\/motion-policy\.sh / { motion_check++; next }
    /^bash packaging\/check-motion-integration\.sh / { motion_check++; next }
    /^bash .*\/check-selinux-integration\.sh / {
        print "bash %{_builddir}/ukectl/tests/native-helpers-payload.sh %{_builddir}/ukectl %{buildroot} %{_specdir}/uke-control.spec \\"
        print "    %{_builddir}/uke-control-motion/uke-control %{_builddir}/uke-control-selinux-integration %{SOURCE65} %{version}"
        trigger_check++
        next
    }
    /^# An erase\/downgrade must not depend on the outgoing helper/ { next }
    /^# UKE_CONTROL_MOTION_POLICY_ERASE_BEGIN$/ {
        print "# Motion policy removal runs after the outgoing files have been processed."
        print "/usr/libexec/.uke-control-motion-erase/policy-%{version} --finish-rpm-erase || exit $?"
        erase++
        skip_erase=1
        next
    }
    /^# UKE_CONTROL_MOTION_POLICY_ERASE_END$/ { skip_erase=0; next }
    skip_erase { next }
    /^%preun -n uke-control$/ {
        print
        print "/usr/libexec/uke-control/motion-policy-erase-%{version} --stage-rpm-erase || exit $?"
        pre++
        next
    }
    /^\/usr\/libexec\/uke-control\/compose-kernel-abi\.awk$/ { awk_file++; next }
    /^\/usr\/libexec\/uke-control\/motion-policy$/ { print; print $0 "-erase-%{version}"; next }
    { print }
    END {
        if (motion != 1 || swap != 1 || legacy_swap != 1 || shutdown != 1 || selinux != 1 ||
            awk_runtime != 1 || swap_check != 1 || motion_check != 2 || trigger_check != 1 ||
            erase != 1 || pre != 1 || awk_file != 1 || skip_swap || skip_erase) {
            printf "Unexpected helper spec matches: motion=%d swap=%d old-swap=%d shutdown=%d selinux=%d awk=%d swap-check=%d motion-check=%d trigger-check=%d erase=%d preun=%d awk-file=%d\n",
                motion, swap, legacy_swap, shutdown, selinux, awk_runtime, swap_check, motion_check,
                trigger_check, erase, pre, awk_file > "/dev/stderr"
            exit 1
        }
    }
' "$spec" > "$spec.tmp"
mv -- "$spec.tmp" "$spec"

sed -i -e 's/^%global uke_control_version 3\.1\.3$/%global uke_control_version 3.1.4/' \
    -e "s/$rust_hash/$next_rust_hash/" \
    -e '/^%changelog$/a\* Mon Nov 30 2026 Uke Linux Maintainers - 3.1.4-1\n- Use native Rust logical swap, SELinux transaction helpers and shutdown tracing.\n' \
    "$spec"

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' --define "_topdir $work" "$spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.1.4-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
