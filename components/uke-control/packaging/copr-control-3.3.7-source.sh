#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 2 ]]; then
    printf 'Usage: %s CONTROL_3.3.6_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

packaging=$(dirname -- "$(realpath -e -- "$0")")
compat=$packaging/../../uke-control-qt/native
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]
parent_hash=891c4261a63bb3c1bb9911f627f9a76ac95dc1b0a4322a7d30ea31741333b350
work=$(mktemp -d)
packed=
trap 'find "$work" -depth -delete; if [[ -n $packed ]]; then unlink "$packed"; fi' EXIT
mkdir -p "$work"/{SOURCES,SPECS,SRPMS}
printf '%s  %s\n' "$parent_hash" "$parent" | sha256sum -c --strict
rpm2cpio "$parent" | (cd "$work/SOURCES"; cpio -idm --quiet --no-absolute-filenames)
spec=$work/SPECS/uke-control.spec
mv -- "$work/SOURCES/uke-control.spec" "$spec"
install -m644 "$compat/posix-spawn-compat.rs" "$compat/posix-spawn-linker.sh" "$work/SOURCES/"
read -r bridge_hash _ < <(sha256sum "$work/SOURCES/posix-spawn-compat.rs")
read -r linker_hash _ < <(sha256sum "$work/SOURCES/posix-spawn-linker.sh")

test "$(grep -Fxc '%global uke_control_version 3.3.6' "$spec")" = 1
! grep -Eq '^Source15[34]:' "$spec"
awk -v bridge="$bridge_hash" -v linker="$linker_hash" '
    function cargo_environment() {
        print "export UKE_SPAWN_COMPAT_OBJECT=\"%{_builddir}/uke-posix-spawn.o\""
        print "export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=\"%{_builddir}/uke-posix-spawn-linker\""
    }
    /^Source152: adreno-conditional-requires.sh$/ {
        print
        print "Source153: posix-spawn-compat.rs"
        print "Source154: posix-spawn-linker.sh"
        sources++; next
    }
    /^%build$/ {
        print
        print "echo " bridge " \"%{SOURCE153}\" | sha256sum -c --strict"
        print "echo " linker " \"%{SOURCE154}\" | sha256sum -c --strict"
        cargo_environment()
        print "rustc --edition=2021 --crate-type=lib --emit=obj -C panic=abort -C opt-level=2 -C relocation-model=pic -o \"$UKE_SPAWN_COMPAT_OBJECT\" \"%{SOURCE153}\""
        print "install -m755 \"%{SOURCE154}\" \"$CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER\""
        build++; next
    }
    /^cmake -S "\$adreno" -B "\$adreno\/build"/ {
        print $0 " \"-DCMAKE_MODULE_LINKER_FLAGS=${LDFLAGS} -Wl,--wrap=posix_spawn_file_actions_addchdir $UKE_SPAWN_COMPAT_OBJECT\""
        adreno++; next
    }
    /^%check$/ {
        print
        cargo_environment()
        print "find %{buildroot} -type f -perm -111 -print0 | while IFS= read -r -d \"\" file; do"
        print "    if readelf --dyn-syms -W \"$file\" > installed-runtime.symbols 2>/dev/null; then"
        print "        if grep -E \"UND.*@GLIBC_2[.]45([[:space:]]|$)\" installed-runtime.symbols; then exit 1; fi"
        print "    fi"
        print "done"
        print "readelf --dyn-syms -W %{buildroot}%{_bindir}/uke-control | grep \"UND.*posix_spawn_file_actions_addchdir_np@GLIBC_2[.]29\""
        print "printf \"Uke Control installed ELF files use the stable glibc spawn ABI.\\n\""
        check++; next
    }
    { print }
    END { if (sources!=1 || build!=1 || adreno!=1 || check!=1) exit 1 }
' "$spec" > "$spec.tmp"
mv -- "$spec.tmp" "$spec"
sed -i -e 's/^%global uke_control_version 3\.3\.6$/%global uke_control_version 3.3.7/' \
    -e '/^%changelog$/a\* Wed Dec 02 2026 Uke Linux Maintainers - 3.3.7-1\n- Link spawn working-directory handling to the stable glibc alias.\n' "$spec"

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' --define "_topdir $work" "$spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.3.7-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
