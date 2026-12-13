#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

if [[ $# != 2 ]]; then
    printf 'Usage: %s CONTROL_3.3.5_SRPM OUTPUT_SRPM\n' "$0" >&2
    exit 64
fi

packaging=$(dirname -- "$(realpath -e -- "$0")")
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
[[ ! -e $output && ! -L $output && -d $(dirname -- "$output") ]]
parent_hash=70c56d6ed3697dd530c63a73e68afad109560a7266fa2942f51de06db9804c46
work=$(mktemp -d)
packed=
trap 'find "$work" -depth -delete; if [[ -n $packed ]]; then unlink "$packed"; fi' EXIT
mkdir -p "$work"/{SOURCES,SPECS,SRPMS}
printf '%s  %s\n' "$parent_hash" "$parent" | sha256sum -c --strict
rpm2cpio "$parent" | (cd "$work/SOURCES"; cpio -idm --quiet --no-absolute-filenames)
spec=$work/SPECS/uke-control.spec
mv -- "$work/SOURCES/uke-control.spec" "$spec"
install -m644 "$packaging/adreno-conditional-requires.sh" "$work/SOURCES/"
read -r generator_hash _ < <(sha256sum "$work/SOURCES/adreno-conditional-requires.sh")

test "$(grep -Fxc '%global uke_control_version 3.3.5' "$spec")" = 1
! grep -q '^Source152:' "$spec"
awk -v digest="$generator_hash" '
    /^# Only the optional project plugin; all its ELF requirements are explicit below[.]$/ {
        print "# Generate optional dependencies from the final Qt plugin with the build chroot RPM tools."
        print "BuildRequires: rpm-build"
        print "%global _local_file_attrs %{?_local_file_attrs}%{?_local_file_attrs::}uke_adreno"
        print "%global __uke_adreno_path ^%{_libdir}/qt6/plugins/ksystemstats/libuke_adreno[.]so$"
        print "%define __uke_adreno_requires /usr/bin/bash %{SOURCE152}"
        print "%global __uke_adreno_provides %{_rpmconfigdir}/elfdeps --provides"
        print "%global __elf_exclude_path ^(/lib/modules/.*[.]ko?([.][[:alnum:]]*)?|%{_libdir}/qt6/plugins/ksystemstats/libuke_adreno[.]so)$"
        print "%global __glibc_exclude_path %{__uke_adreno_path}"
        section=1; header++; next
    }
    section && /^%global __requires_exclude_from / { old_filter++; next }
    section && /^Requires: [(].* if ksystemstats[)]$/ { old_dep++; next }
    section { section=0 }
    /^Source151: legacy-speaker-motion-migrations.fixture$/ {
        print; print "Source152: adreno-conditional-requires.sh"; added_source++; next
    }
    /^jq -R -s .*adreno-plugin-deps[.]json$/ {
        print "echo " digest " \"%{SOURCE152}\" | sha256sum -c --strict"
        prepared++; next
    }
    /^bash .*\/check-adaptive-plugin-deps[.]sh / {
        if (getline != 1) exit 1
        if ($1 == "\"$adreno/build/libuke_adreno.so\"") {
            print "bash \"%{SOURCE152}\" \"$adreno/build/libuke_adreno.so\" > \"$adreno/generated-plugin.requires\""
            build++; if (getline != 1 || $0 !~ /\/plugin-elf[.]requires$/) exit 1
        } else if ($1 == "%{buildroot}/usr/lib64/qt6/plugins/ksystemstats/libuke_adreno.so") {
            if (getline != 1 || $0 !~ /\/adreno-plugin-deps[.]json /) exit 1
            if (getline != 1 || $0 !~ /\/installed-plugin-elf[.]requires$/) exit 1
            print "adreno=%{_builddir}/uke-control-adaptive/adreno-rust"
            print "bash \"%{SOURCE152}\" %{buildroot}%{_libdir}/qt6/plugins/ksystemstats/libuke_adreno.so > \"$adreno/installed-plugin.requires\""
            print "cmp \"$adreno/generated-plugin.requires\" \"$adreno/installed-plugin.requires\""
            print "printf \"Adreno plugin runtime dependencies follow the final build and remain conditional on KSystemStats.\\n\""
            check++
        } else exit 1
        next
    }
    { print }
    END {
        if (section || header!=1 || old_filter!=1 || old_dep!=31 || added_source!=1 ||
            prepared!=1 || build!=1 || check!=1) exit 1
    }
' "$spec" > "$spec.tmp"
mv -- "$spec.tmp" "$spec"
sed -i -e 's/^%global uke_control_version 3\.3\.5$/%global uke_control_version 3.3.6/' \
    -e '/^%changelog$/a\* Wed Dec 02 2026 Uke Linux Maintainers - 3.3.6-1\n- Derive conditional Adreno plugin dependencies with the current Fedora RPM tools.\n' "$spec"

rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' --define "_topdir $work" "$spec"
packed=$(mktemp -- "$(dirname -- "$output")/.uke-control-source.XXXXXXXX")
install -m644 "$work/SRPMS/uke-control-3.3.6-1.fc46.src.rpm" "$packed"
ln -T -- "$packed" "$output"
