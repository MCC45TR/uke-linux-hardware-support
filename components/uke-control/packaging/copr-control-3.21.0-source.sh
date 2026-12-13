#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 2 ]]; then
    printf 'Usage: %s CONTROL_3.20.0_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

component=$(realpath -e "$(dirname -- "$0")/..")
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]

parent_hash=29289463d74658e1746e597923e2b66c43bc90091403e5f303c0b587a7e871b5
rust_hash=bc72df5c009a6b03ec815028c14b551a5bb947596eed7f17eda54254399b411a
epoch=1796259060
printf '%s  %s\n' "$parent_hash" "$parent" | sha256sum -c --strict

work=$(mktemp -d)
packed=
cleanup() {
    find "$work" -xdev -depth -delete
    if [[ -n $packed ]]; then unlink -- "$packed"; fi
}
trap cleanup EXIT
mkdir -p "$work"/{SOURCES,SPECS,SRPMS,archive}
rpm2cpio "$parent" | (cd "$work/SOURCES"; cpio -idm --quiet --no-absolute-filenames)
archive=$work/SOURCES/ukectl-rust-startup.tar.xz
spec=$work/SPECS/uke-control.spec
mv -- "$work/SOURCES/uke-control.spec" "$spec"
printf '%s  %s\n' "$rust_hash" "$archive" \
    eace03d08f7f1ade03e7a9103de485afd653b062a5cad2e7cff8ea53ffbc3baf "$work/SOURCES/uke-userspace-rollback" \
    5a0f106f4d4d03fa25960eb65629d4a9804cb35c4ec3b0f3139e524c77e824d9 "$work/SOURCES/userspace-rollback.md" |
    sha256sum -c --strict
tar -xmJf "$archive" -C "$work/archive"

for change in 8c2714ef 728ecbec f04aa979 ee1d6aef; do
    git -C "$component" show --format= --unified=1 "$change" -- ':(top)components/uke-control/ukectl' |
        (cd "$work/archive"; git apply -p3)
done
git -C "$component" show 8bf9e6db:components/uke-control/src/uke-userspace-rollback > "$work/SOURCES/uke-userspace-rollback"
git -C "$component" show 8bf9e6db:components/uke-control/docs/guides/userspace-rollback.md > "$work/SOURCES/userspace-rollback.md"

manifest=$work/archive/ukectl/Cargo.toml
[[ $(grep -Fxc 'version = "3.20.0"' "$manifest") == 1 ]]
sed -i 's/^version = "3[.]20[.]0"$/version = "3.21.0"/' "$manifest"
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" \
    -C "$work/archive" ukectl
read -r updated_hash _ < <(sha256sum "$archive")

awk -v prior="$rust_hash" -v current="$updated_hash" '
    $1 == "%global" && $2 == "uke_control_version" && $3 == "3.20.0" {
        print "%global uke_control_version 3.21.0"; version++; next
    }
    $1 == "echo" && $2 == prior && $3 == "\"%{SOURCE144}\"" {
        print "echo " current " \"%{SOURCE144}\" | sha256sum -c --strict"
        source_rust++; next
    }
    /^cargo test --offline --target-dir target --lib pen_dock:: -- --nocapture$/ {
        print
        print "cargo test --offline --target-dir target --lib io_budget:: -- --nocapture"
        print "cargo test --offline --target-dir target --lib uvc_webcam:: -- --nocapture"
        print "LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control io-budget --help | grep -F -- \"--limits READ_MB_S WRITE_MB_S READ_IOPS WRITE_IOPS\""
        print "LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control video usb-webcam --help | grep -F -- \"--screen\""
        budget_check++; next
    }
    /^test "\$status" = 64; grep -F "stage OFFLINE_ROOT" rollback-help.log$/ {
        print
        print "grep -F \"verify OFFLINE_ROOT BUNDLE MANIFEST_SHA256\" rollback-help.log"
        rollback_check++; next
    }
    /^\* Thu Dec 03 2026 Uke Linux Maintainers - 3[.]20[.]0-1$/ {
        print "* Thu Dec 03 2026 Uke Linux Maintainers - 3.21.0-1"
        print "- Set custom bandwidth and operation limits for an individual I/O job."
        print "- Share a portal-selected display or window through USB webcam output."
        print "- Verify terminal menu coverage against the shipped action catalog."
        print "- Verify files in an offline rollback root against the signed package bundle."
        print ""; changelog++
    }
    { print }
    END { if (version!=1 || source_rust!=1 || budget_check!=1 || rollback_check!=1 || changelog!=1) exit 1 }
' "$spec" > "$spec.tmp"
mv -- "$spec.tmp" "$spec"
touch --date="@$epoch" "$spec" "$archive" "$work/SOURCES/"{uke-userspace-rollback,userspace-rollback.md}

(
    cd "$work"
    rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
        --define 'use_source_date_epoch_as_buildtime 1' --define '_topdir .' SPECS/uke-control.spec
)
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.21.0-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
