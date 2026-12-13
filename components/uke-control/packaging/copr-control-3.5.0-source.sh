#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 2 ]]; then
    printf 'Usage: %s CONTROL_3.4.0_PREPARED_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

component=$(realpath -e "$(dirname -- "$0")/..")
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]
parent_hash=ef811d990b235454d06e4bb0568c114f80efaf3854bcda4dcbc58b76db193710
rust_hash=12b0de7916952ee88c249936900145b9eb2a890afdcfa4b5e60180e8bed39106
printf '%s  %s\n' "$parent_hash" "$parent" | sha256sum -c --strict

work=$(mktemp -d)
packed=
cleanup() {
    find "$work" -depth -delete
    if [[ -n $packed ]]; then unlink -- "$packed"; fi
}
trap cleanup EXIT
mkdir -p "$work"/{SOURCES,SPECS,SRPMS,archive}
rpm2cpio "$parent" | (cd "$work/SOURCES"; cpio -idm --quiet --no-absolute-filenames)
archive=$work/SOURCES/ukectl-rust-startup.tar.xz
spec=$work/SPECS/uke-control.spec
mv -- "$work/SOURCES/uke-control.spec" "$spec"
printf '%s  %s\n' "$rust_hash" "$archive" | sha256sum -c --strict
tar -xJf "$archive" -C "$work/archive"
native=$work/archive/ukectl
for relative in Cargo.toml src/{battery,display,help,media_signals,usb_gadget}.rs \
    src/battery/pen.rs src/display/plan.rs src/bin/ukectl-cli/main.rs \
    src/usb_gadget/{admission,contract,gadget,pen}.rs; do
    install -Dm644 "$component/ukectl/$relative" "$native/$relative"
done
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" \
    -C "$work/archive" ukectl
read -r updated_hash _ < <(sha256sum "$archive")

awk -v prior="$rust_hash" -v current="$updated_hash" '
    /^%global uke_control_version 3[.]4[.]0$/ {
        print "%global uke_control_version 3.5.0"
        version++; next
    }
    $1 == "echo" && $2 == prior && $3 == "\"%{SOURCE144}\"" {
        print "echo " current " \"%{SOURCE144}\" | sha256sum -c --strict"
        source_rust++; next
    }
    /^cargo test --offline --target-dir target --lib diagnostic_events:: -- --nocapture$/ {
        print
        print "cargo test --offline --target-dir target --lib battery::pen:: -- --nocapture"
        print "cargo test --offline --target-dir target --lib display::plan:: -- --nocapture"
        print "cargo test --offline --target-dir target --lib usb_gadget:: -- --nocapture"
        print "LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control battery --help | grep -F \"battery pen\""
        print "LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control usb --help | grep -F \"usb pen-share\""
        print "LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control display --help | grep -F \"display plan\""
        native_test++; next
    }
    /^%changelog$/ {
        print
        print "* Wed Dec 02 2026 Uke Linux Maintainers - 3.5.0-1"
        print "- Add a Focus Pen battery command, USB digitizer mode and display budget planner."
        print ""
        changelog++; next
    }
    { print }
    END { if (version!=1 || source_rust!=1 || native_test!=1 || changelog!=1) exit 1 }
' "$spec" > "$spec.tmp"
mv -- "$spec.tmp" "$spec"

(
    cd "$work"
    rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
        --define 'use_source_date_epoch_as_buildtime 1' --define '_topdir .' SPECS/uke-control.spec
)
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.5.0-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
