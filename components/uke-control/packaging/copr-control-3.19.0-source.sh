#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 2 ]]; then
    printf 'Usage: %s CONTROL_3.18.0_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

component=$(realpath -e "$(dirname -- "$0")/..")
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]

parent_hash=10518ae570ad3d7551e650facda121068506dae4651e621974c73cc5f913b81e
rust_hash=3adb489d1f2ac61b2aa84db3dfda36287716caf69401aea4ee71f9dc78b203e4
epoch=1796256480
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
launcher=$work/SOURCES/uke-fex-vulkan
guide=$work/SOURCES/fex-vulkan.md
mv -- "$work/SOURCES/uke-control.spec" "$spec"
printf '%s  %s\n' "$rust_hash" "$archive" \
    "18663ea0f6a2e7b9026ff04954779a13e3e94fd3feaef5463972568a4f411880" "$launcher" \
    "620f8be8c1c04020b791c03e266e23bcfd8ec58dd4021633dafad52120834cce" "$guide" | sha256sum -c --strict
tar -xmJf "$archive" -C "$work/archive"

for change in d4ed464a 3abd7846; do
    git -C "$component" show --format= --unified=1 "$change" -- ':(top)components/uke-control/ukectl' |
        (cd "$work/archive"; git apply -p3)
done
git -C "$component" show ae90fead:components/uke-control/src/uke-fex-vulkan > "$launcher"
git -C "$component" show ae90fead:components/uke-control/docs/guides/fex-vulkan.md > "$guide"

manifest=$work/archive/ukectl/Cargo.toml
[[ $(grep -Fxc 'version = "3.18.0"' "$manifest") == 1 ]]
sed -i 's/^version = "3[.]18[.]0"$/version = "3.19.0"/' "$manifest"

tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" \
    -C "$work/archive" ukectl
read -r updated_hash _ < <(sha256sum "$archive")

awk -v prior="$rust_hash" -v current="$updated_hash" '
    $1 == "%global" && $2 == "uke_control_version" && $3 == "3.18.0" {
        print "%global uke_control_version 3.19.0"; version++; next
    }
    $1 == "echo" && $2 == prior && $3 == "\"%{SOURCE144}\"" {
        print "echo " current " \"%{SOURCE144}\" | sha256sum -c --strict"
        source_rust++; next
    }
    /^cargo test --offline --target-dir target --lib battery::pen:: -- --nocapture$/ {
        print
        print "cargo test --offline --target-dir target --lib pen_dock:: -- --nocapture"
        print "cargo test --offline --target-dir target --lib hdr_convert:: -- --nocapture"
        print "cargo test --offline --target-dir target --lib media_output:: -- --nocapture"
        print "LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control battery --help | grep -F \"uke-control battery pen-dock\""
        print "LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control video hdr-to-sdr --help | grep -Fx \"ukectl video hdr-to-sdr INPUT NEW_OUTPUT.mkv\""
        pen_check++; next
    }
    /^%\{buildroot\}%\{_bindir\}\/uke-fex-vulkan --help \| grep -F "x86-64 Wayland"$/ {
        print
        print "%{buildroot}%{_bindir}/uke-fex-vulkan --help | grep -F -- \"--wine-prepare\""
        fex_check++; next
    }
    /^\* Thu Dec 03 2026 Uke Linux Maintainers - 3[.]18[.]0-1$/ {
        print "* Thu Dec 03 2026 Uke Linux Maintainers - 3.19.0-1"
        print "- Read Focus Pen dock telemetry from the opt-in kernel provider."
        print "- Prepare private Wine prefixes with verified 64-bit DXVK pairs."
        print "- Convert tagged BT.2020 PQ video files to BT.709 SDR."
        print ""; changelog++
    }
    { print }
    END { if (version!=1 || source_rust!=1 || pen_check!=1 || fex_check!=1 || changelog!=1) exit 1 }
' "$spec" > "$spec.tmp"
mv -- "$spec.tmp" "$spec"
touch --date="@$epoch" "$spec" "$archive" "$launcher" "$guide"

(
    cd "$work"
    rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
        --define 'use_source_date_epoch_as_buildtime 1' --define '_topdir .' SPECS/uke-control.spec
)
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.19.0-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
