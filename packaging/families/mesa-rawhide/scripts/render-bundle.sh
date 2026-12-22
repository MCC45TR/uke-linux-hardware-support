#!/usr/bin/env bash
set -Eeuo pipefail
export LC_ALL=C
source scripts/libclc22.sh

top=$1 adapter=$2 version=$3 release=$4
base=$top/SOURCES/uke-mesa.spec
spec=$top/SPECS/uke-mesa.spec
[[ $version =~ ^26\.3\.[0-9]+$ && $release =~ ^[1-9][0-9]*\.fc46$ ]]
[[ ${FEDORA_RELEASE:?} =~ ^[1-9][0-9]*\.fc46$ ]]
[[ $(grep -Fxc 'mkdir -p uke-native-contract' "$adapter") == 1 ]]
for section in prep build install check; do
    [[ $(grep -Fxc "%$section" "$adapter") == 1 ]]
done

# Keep Fedora's compiler requirements, source preparation and build flags.
# Apply the P030 patch after the adapter's patches and before its self-tests.
# The cumulative spec owns the combined payload, development packages and
# TP10 color checks. Its capability EVR tracks Fedora's driver release.
awk -v version="$version" -v release="$release" -v fedora="$FEDORA_RELEASE" '
    NR==FNR {
        if (/^BuildRequires:/) { deps=deps $0 "\n" }
        if (/^%prep$/) { body=1 }
        if (/^%install$/) { body=0 }
        if (/^mkdir -p uke-native-contract$/) {
            build=build "/usr/bin/patch -p1 --batch --fuzz=0 < %{SOURCE1}\n"
        }
        if (body) { build=build $0 "\n" }
        next
    }
    /^%changelog$/ { exit }
    /^Release:/ { print "Release: " release; next }
    /^BuildRequires: rpm cpio coreutils bash$/ { print; printf "%s",deps; next }
    /^BuildRequires:/ { next }
    /^%prep$/ { printf "%s",build; skip=1 }
    /^%install$/ { skip=0 }
    !skip {
        gsub(/26[.]3[.]1-1[.]fc46/,"26.3.1-" fedora)
        gsub(/26[.]3[.]1/,version)
        print
    }
    END { if (!length(deps) || !length(build) || skip) exit 1 }
' "$adapter" "$base" | rebind_libclc22 "${LIBCLC22_EVR:?}" > "$spec"
# Only paths and link targets in this inventory contain the Mesa version.
sed -i "s/libgallium-26[.]3[.]1[.]so/libgallium-$version.so/g" "$top/SOURCES/payload.tsv"
grep -Fxq '/usr/bin/patch -p1 --batch --fuzz=0 < %{SOURCE1}' "$spec"
# shellcheck disable=SC2016
grep -Fxq '"$work/uke-tp10-color"' "$spec"
{
    echo "%changelog"
    printf "* %s Senemos Maintainers <75160848+MCC45TR@users.noreply.github.com> - %s-%s\n" \
        "$(date -u -d "@${SOURCE_DATE_EPOCH:?}" '+%a %b %d %Y')" "$version" "$release"
    printf -- "- Build Fedora Mesa %s-%s with LLVM 22 SPIR-V capabilities for %s.\n" \
        "$version" "$FEDORA_RELEASE" "$LIBCLC22_EVR"
} >> "$spec"
bash scripts/nv12.sh "$top"
# Check the expanded RPM headers before allowing the workflow to submit.
{
    for name in uke-mesa uke-mesa-{libEGL,libGL,libgbm,libOpenCL}-devel; do
        printf '%s %s-%s\n' "$name" "$version" "$release"
    done
} > "$top/expected-packages"
rpmspec --target aarch64 -q --qf '%{NAME} %{VERSION}-%{RELEASE}\n' "$spec" > "$top/packages"
diff -u "$top/expected-packages" "$top/packages"
rpmspec --target aarch64 -q --provides "$spec" > "$top/provides"
for capability in libclc22-spirv 'libclc22-spirv(aarch-64)'; do
    grep -Fxq "$capability = $LIBCLC22_EVR" "$top/provides"
done
# These are the private staging copies. Keep upstream file contents intact.
touch -d "@$SOURCE_DATE_EPOCH" "$spec" "$top"/SOURCES/*
rpmbuild -bs --target aarch64 --define "_topdir $top" \
    --define "_buildhost uke-mesa" --define "use_source_date_epoch_as_buildtime 1" "$spec"
