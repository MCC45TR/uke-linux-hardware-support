#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 2 ]]; then
    printf 'Usage: %s CONTROL_3.19.1_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

component=$(realpath -e "$(dirname -- "$0")/..")
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]

parent_hash=0d4f416b9b7f6d1dc5ae6d53d26531de41de3ea5307e2811eec66884915b244c
rust_hash=bc80a0f1d8d7c7ccdde2d40b2c235ee027ac2c225f58ea2a6e6970edfe369d32
epoch=1796257920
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
(
    cd "$work/SOURCES"
    printf '%s  %s\n' "$rust_hash" ukectl-rust-startup.tar.xz \
        41473e6fd60ca3940d65d7064b3b5db8300959fa08eea7e9df6a20dadb10f497 uke-playback-fallback.lua \
        ea8e6bb71f449f13cc45ce1b0d5de10a16a0575dc870d622c86c5b16079aec18 97-uke-playback-fallback.conf \
        eb2df60bc3b759c272130351525c3c9cdd656ccf6494de138fca96dfc7a77588 playback-fallback.sh \
        53a72a4f739d0f027fc35a2ad35752fbe042763ef16d2604bcefb2429aed424a audio-fallback.md |
        sha256sum -c --strict
)
tar -xmJf "$archive" -C "$work/archive"

for change in 93c4c6ad 975be0a6; do
    git -C "$component" show --format= --unified=1 "$change" -- ':(top)components/uke-control/ukectl' |
        (cd "$work/archive"; git apply -p3)
done
git -C "$component" show e0c97b8c:components/uke-control/src/uke-playback-fallback.lua > "$work/SOURCES/uke-playback-fallback.lua"
git -C "$component" show e0c97b8c:components/uke-control/tests/playback-fallback.sh > "$work/SOURCES/playback-fallback.sh"
git -C "$component" show e0c97b8c:components/uke-control/docs/guides/audio-fallback.md > "$work/SOURCES/audio-fallback.md"

manifest=$work/archive/ukectl/Cargo.toml
[[ $(grep -Fxc 'version = "3.19.1"' "$manifest") == 1 ]]
sed -i 's/^version = "3[.]19[.]1"$/version = "3.20.0"/' "$manifest"
tar --sort=name --mtime=@1793577600 --owner=0 --group=0 --numeric-owner -cJf "$archive" \
    -C "$work/archive" ukectl
read -r updated_hash _ < <(sha256sum "$archive")

awk -v prior="$rust_hash" -v current="$updated_hash" '
    $1 == "%global" && $2 == "uke_control_version" && $3 == "3.19.1" {
        print "%global uke_control_version 3.20.0"; version++; next
    }
    $1 == "echo" && $2 == prior && $3 == "\"%{SOURCE144}\"" {
        print "echo " current " \"%{SOURCE144}\" | sha256sum -c --strict"
        source_rust++; next
    }
    /^cargo test --offline --target-dir target --lib pen_dock:: -- --nocapture$/ {
        print
        print "cargo test --offline --target-dir target --lib cec:: -- --nocapture"
        print "cargo test --offline --target-dir target --lib report::graphics:: -- --nocapture"
        print "LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/uke-control cec --help | grep -F \"cec active-source /dev/cecN\""
        cec_check++; next
    }
    /^\* Thu Dec 03 2026 Uke Linux Maintainers - 3[.]19[.]1-1$/ {
        print "* Thu Dec 03 2026 Uke Linux Maintainers - 3.20.0-1"
        print "- Control a television over a configured HDMI CEC adapter."
        print "- Select optional microphone fallback order through the stock WirePlumber graph."
        print "- Include the active KDE Wayland rendering backend in local diagnostics."
        print ""; changelog++
    }
    { print }
    END { if (version!=1 || source_rust!=1 || cec_check!=1 || changelog!=1) exit 1 }
' "$spec" > "$spec.tmp"
mv -- "$spec.tmp" "$spec"
touch --date="@$epoch" "$spec" "$archive" "$work/SOURCES/"{uke-playback-fallback.lua,playback-fallback.sh,audio-fallback.md}

(
    cd "$work"
    rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
        --define 'use_source_date_epoch_as_buildtime 1' --define '_topdir .' SPECS/uke-control.spec
)
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.20.0-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
