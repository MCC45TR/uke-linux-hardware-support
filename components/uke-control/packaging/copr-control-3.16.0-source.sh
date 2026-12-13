#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 2 ]]; then
    printf 'Usage: %s CONTROL_3.15.0_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

component=$(realpath -e "$(dirname -- "$0")/..")
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]
parent_hash=fb99545831f85e99f3c086098a3f22057bea903e0dee6f3d4b68b9a0bab439a3
rust_hash=fb1fccbdd8dd2b36e795c1d948631a43e9f47aa23edd436abe690f92bd555e0c
epoch=1796259000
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
printf '%s  %s\n' "$rust_hash" "$archive" | sha256sum -c --strict
tar -xmJf "$archive" -C "$work/archive"

for change in 501711d6 030bcff3 01fdb472 68533467
do
    git -C "$component" show --format= --unified=1 "$change" -- ':(top)components/uke-control/ukectl' |
        (cd "$work/archive"; git apply -p3)
done
manifest=$work/archive/ukectl/Cargo.toml
[[ $(grep -Fxc 'version = "3.15.0"' "$manifest") == 1 ]]
sed -i 's/^version = "3[.]15[.]0"$/version = "3.16.0"/' "$manifest"
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" \
    -C "$work/archive" ukectl
read -r updated_hash _ < <(sha256sum "$archive")

(cd "$work/SPECS"; git apply "$component/packaging/ethernet-autosuspend-spec.patch")
for input in docs/guides/ethernet-autosuspend.md src/uke-userspace-rollback docs/guides/userspace-rollback.md; do
    dest="$work/SOURCES/${input##*/}"
    [[ ! -e $dest && ! -L $dest ]]
    install -m644 "$component/$input" "$dest"
    touch --date="@$epoch" "$dest"
done
for input in src/uke-kwin-fallback tests/kwin-fallback.sh; do
    dest="$work/SOURCES/${input##*/}"
    [[ -f $dest && ! -L $dest ]]
    install -m644 "$component/$input" "$dest"
    touch --date="@$epoch" "$dest"
done

awk -v prior="$rust_hash" -v current="$updated_hash" '
    $1 == "%global" && $2 == "uke_control_version" && $3 == "3.15.0" {
        print "%global uke_control_version 3.16.0"; version++; next
    }
    $1 == "echo" && $2 == prior && $3 == "\"%{SOURCE144}\"" {
        print "echo " current " \"%{SOURCE144}\" | sha256sum -c --strict"
        source_rust++; next
    }
    /^Source186: ethernet-autosuspend[.]md$/ {
        print
        print "Source190: uke-userspace-rollback"
        print "Source191: userspace-rollback.md"
        print "Requires: /usr/bin/tar /usr/bin/awk"
        print "Recommends: ((pipewire-gstreamer and gstreamer1-plugins-base) if wireplumber)"
        source_rollback++; next
    }
    $1 == "install" && $3 == "%{SOURCE186}" {
        print
        print "install -Dpm755 %{SOURCE190} %{buildroot}%{_bindir}/uke-userspace-rollback"
        print "install -Dpm644 %{SOURCE191} %{buildroot}%{_docdir}/uke-control/userspace-rollback.md"
        install_rollback++; next
    }
    /^%check$/ {
        print
        print "cmp %{SOURCE190} %{buildroot}%{_bindir}/uke-userspace-rollback"
        print "bash -n %{buildroot}%{_bindir}/uke-userspace-rollback"
        print "status=0; %{buildroot}%{_bindir}/uke-userspace-rollback >/dev/null 2>rollback-help.log || status=$?"
        print "test \"$status\" = 64; grep -F \"stage OFFLINE_ROOT\" rollback-help.log"
        check_rollback++; next
    }
    /^cargo test .* --lib link::runtime_pm:: / {
        print
        print "cargo test --offline --target-dir target --lib audio_monitor:: -- --nocapture"
        print "LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control audio monitor --help | grep -F \"audio monitor SOURCE_SERIAL SINK_SERIAL\""
        check_audio++; next
    }
    /^%doc %[{]_docdir[}][/]uke-control[/]local-ai[.]md$/ {
        print
        print "%{_bindir}/uke-userspace-rollback"
        print "%doc %{_docdir}/uke-control/userspace-rollback.md"
        files_rollback++; next
    }
    /^\* Thu Dec 03 2026 Uke Linux Maintainers - 3[.]15[.]0-1$/ {
        print "* Thu Dec 03 2026 Uke Linux Maintainers - 3.16.0-1"
        print "- Stage a signed userspace RPM rollback on a new offline Fedora root."
        print "- Add a KWin software cursor profile independent of direct scanout."
        print "- Lease runtime power management for the fitted USB Ethernet adapter."
        print "- Monitor explicitly selected PipeWire audio nodes with bounded latency."
        print "- Qualify the new night charging command and preserve legacy CLI parity."
        print ""; changelog++
    }
    { print }
    END { if (version!=1 || source_rust!=1 || source_rollback!=1 || install_rollback!=1 ||
               check_rollback!=1 || check_audio!=1 || files_rollback!=1 || changelog!=1) exit 1 }
' "$spec" > "$spec.tmp"
mv -- "$spec.tmp" "$spec"
touch --date="@$epoch" "$spec" "$archive"

(
    cd "$work"
    rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
        --define 'use_source_date_epoch_as_buildtime 1' --define '_topdir .' SPECS/uke-control.spec
)
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.16.0-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
