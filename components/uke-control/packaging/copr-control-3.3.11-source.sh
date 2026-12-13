#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 2 ]]; then
    printf 'Usage: %s CONTROL_3.3.10_SUBMITTED_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

component=$(realpath -e "$(dirname -- "$0")/..")
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]
printf '%s  %s\n' d761aae1d87ef57cab08318860437585e0107f81a84bc6de39e50e0f529a87c0 "$parent" |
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
install -m644 "$component/packaging/96-uke-microphone-policy.conf" "$work/SOURCES/"
read -r native _ < <(sha256sum "$work/SOURCES/wireplumber-microphone.rs")
read -r adapter _ < <(sha256sum "$work/SOURCES/uke-microphone.lua")
read -r fixture _ < <(sha256sum "$work/SOURCES/wireplumber-microphone.sh")

read -r config _ < <(sha256sum "$work/SOURCES/96-uke-microphone-policy.conf")

awk -v native="$native" -v adapter="$adapter" -v fixture="$fixture" -v config="$config" '
    /^%global uke_control_version 3[.]3[.]10$/ {
        print "%global uke_control_version 3.3.11"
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
    /^echo [0-9a-f]+ "%\{SOURCE157\}" / {
        print "echo " config " \"%{SOURCE157}\" | sha256sum -c --strict"
        config_source++; next
    }
    /^%changelog$/ {
        print
        print "* Wed Dec 02 2026 Uke Linux Maintainers - 3.3.11-1"
        print "- Subscribe to WirePlumber preferences and node lifecycle in Rust."
        print ""
        next
    }
    { print }
    END {
        if (version!=1 || module_source!=1 || adapter_source!=1 || fixture_source!=1 || config_source!=1) exit 1
    }
' "$spec" > "$spec.tmp"
mv "$spec.tmp" "$spec"

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' --define "_topdir $work" "$spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.3.11-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
