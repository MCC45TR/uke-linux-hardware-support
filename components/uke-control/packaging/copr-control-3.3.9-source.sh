#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 2 ]]; then
    printf 'Usage: %s CONTROL_3.3.8_SUBMITTED_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

component=$(realpath -e "$(dirname -- "$0")/..")
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]
printf '%s  %s\n' 8020ef4c87aceb3e6a694e1156ae8588735fcf33412e7ab5252523b696e32f78 "$parent" |
    sha256sum -c --strict

work=$(mktemp -d)
packed=
cleanup() {
    find "$work" -depth -delete
    if [[ -n $packed ]]; then unlink -- "$packed"; fi
}
trap cleanup EXIT
mkdir -p "$work"/{SOURCES,SPECS,SRPMS}
rpm2cpio "$parent" | (cd "$work/SOURCES"; cpio -idm --quiet --no-absolute-filenames)
spec=$work/SPECS/uke-control.spec
mv -- "$work/SOURCES/uke-control.spec" "$spec"
install -m644 "$component/src/"{wireplumber-microphone.rs,uke-microphone.lua} "$work/SOURCES/"
install -m644 "$component/tests/wireplumber-microphone.sh" "$work/SOURCES/"
read -r native _ < <(sha256sum "$work/SOURCES/wireplumber-microphone.rs")
read -r adapter _ < <(sha256sum "$work/SOURCES/uke-microphone.lua")
read -r fixture _ < <(sha256sum "$work/SOURCES/wireplumber-microphone.sh")

awk -v native="$native" -v adapter="$adapter" -v fixture="$fixture" '
    /^%global uke_control_version 3[.]3[.]8$/ {
        print "%global uke_control_version 3.3.9"
        version++; next
    }
    /^echo [0-9a-f]+ "%\{SOURCE155\}" / {
        print "echo " native " \"%{SOURCE155}\" | sha256sum -c --strict"
        module_source++; next
    }
    /^echo [0-9a-f]+ "%\{SOURCE156\}" / {
        print "echo " adapter " \"%{SOURCE156}\" | sha256sum -c --strict"
        adapter_source++; next
    }
    /^echo [0-9a-f]+ "%\{SOURCE158\}" / {
        print "echo " fixture " \"%{SOURCE158}\" | sha256sum -c --strict"
        fixture_source++; next
    }
    /^%check$/ {
        print
        print "rustc --edition=2021 --test %{SOURCE155} -o %{_builddir}/wireplumber-microphone-test"
        print "%{_builddir}/wireplumber-microphone-test"
        check++; next
    }
    /^%changelog$/ {
        print
        print "* Wed Dec 02 2026 Uke Linux Maintainers - 3.3.9-1"
        print "- Keep fitted channel verification and recording-aware loopback lifetime in Rust."
        print ""
        next
    }
    { print }
    END {
        if (version!=1 || module_source!=1 || adapter_source!=1 || fixture_source!=1 || check!=1) exit 1
    }
' "$spec" > "$spec.tmp"
mv "$spec.tmp" "$spec"

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' --define "_topdir $work" "$spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.3.9-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
