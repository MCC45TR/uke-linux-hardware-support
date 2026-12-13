#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 2 ]]; then
    printf 'Usage: %s SIGNED_CONTROL_3.3.7_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

component=$(realpath -e "$(dirname -- "$0")/..")
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]
printf '%s  %s\n' 8142df80a9bd934f3e4671b4ce8ecbd913e4fea2dbd59c2a9a94e66695cbbf01 "$parent" |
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
inputs=(src/wireplumber-microphone.rs src/uke-microphone.lua
        packaging/96-uke-microphone-policy.conf tests/wireplumber-microphone.sh)
for input in "${inputs[@]}"; do
    install -m644 "$component/$input" "$work/SOURCES/"
done
read -r native _ < <(sha256sum "$work/SOURCES/wireplumber-microphone.rs")
read -r adapter _ < <(sha256sum "$work/SOURCES/uke-microphone.lua")
read -r config _ < <(sha256sum "$work/SOURCES/96-uke-microphone-policy.conf")
read -r fixture _ < <(sha256sum "$work/SOURCES/wireplumber-microphone.sh")

! grep -Eq '^Source15[5-8]:|^%global __requires_exclude ' "$spec"
awk -v native="$native" -v adapter="$adapter" -v config="$config" -v fixture="$fixture" '
    /^%global uke_control_version 3[.]3[.]7$/ {
        print "%global uke_control_version 3.3.8"
        version++; next
    }
    /^Source154: posix-spawn-linker.sh$/ {
        print
        print "Source155: wireplumber-microphone.rs"
        print "Source156: uke-microphone.lua"
        print "Source157: 96-uke-microphone-policy.conf"
        print "Source158: wireplumber-microphone.sh"
        print "BuildRequires: pkgconfig(wireplumber-0.5) pkgconfig(gobject-2.0)"
        print "# The module is loaded by the optional original WirePlumber process."
        print "%global __requires_exclude ^libwireplumber-0[.]5[.]so[.]0.*$"
        sources++; next
    }
    /^%build$/ {
        print
        print "echo " native " \"%{SOURCE155}\" | sha256sum -c --strict"
        print "echo " adapter " \"%{SOURCE156}\" | sha256sum -c --strict"
        print "echo " config " \"%{SOURCE157}\" | sha256sum -c --strict"
        print "echo " fixture " \"%{SOURCE158}\" | sha256sum -c --strict"
        print "rustc --edition=2021 --crate-type=cdylib -C opt-level=2 -C panic=abort %{SOURCE155} -o %{_builddir}/libwireplumber-module-uke-microphone-policy.so"
        build++; next
    }
    /^install -Dm644 src\/uke-microphone.lua / {
        print "install -Dm644 %{SOURCE156} %{buildroot}%{_datadir}/wireplumber/scripts/uke-microphone.lua"
        adapter_install++; next
    }
    /^install -Dm644 src\/uke-microphone-policy.lua / {
        print "install -Dm755 %{_builddir}/libwireplumber-module-uke-microphone-policy.so %{buildroot}%{_libdir}/wireplumber-0.5/libwireplumber-module-uke-microphone-policy.so"
        native_install++; next
    }
    /^install -Dm644 packaging\/96-uke-microphone-policy.conf / {
        print "install -Dm644 %{SOURCE157} %{buildroot}%{_datadir}/wireplumber/wireplumber.conf.d/96-uke-microphone-policy.conf"
        config_install++; next
    }
    /^%check$/ {
        print
        print "bash %{SOURCE158} %{buildroot}%{_libdir}/wireplumber-0.5/libwireplumber-module-uke-microphone-policy.so %{_libdir}/wireplumber-0.5"
        check++; next
    }
    /^\/usr\/share\/wireplumber\/scripts\/lib\/uke-microphone-policy[.]lua$/ {
        print "%{_libdir}/wireplumber-0.5/libwireplumber-module-uke-microphone-policy.so"
        manifest++; next
    }
    /^%changelog$/ {
        print
        print "* Wed Dec 02 2026 Uke Linux Maintainers - 3.3.8-1"
        print "- Move Uke microphone routing decisions into a native WirePlumber module."
        print ""
        next
    }
    { print }
    END {
        if (version!=1 || sources!=1 || build!=1 || adapter_install!=1 || native_install!=1 ||
            config_install!=1 || check!=1 || manifest!=1) exit 1
    }
' "$spec" > "$spec.tmp"
mv "$spec.tmp" "$spec"

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' --define "_topdir $work" "$spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.3.8-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
