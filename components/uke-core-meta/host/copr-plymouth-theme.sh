#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail
export LC_ALL=C

if [[ $# -ne 2 ]]; then
    printf 'Usage: %s CORE_META_1.0.8_SRPM OUTPUT_DIRECTORY\n' "$0" >&2
    exit 64
fi
component=$(realpath -e "$(dirname -- "$0")/..")
theme=$component/../uke-desktop-packaging
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
printf '%s  %s\n' c1da169e5cae6de5dd7ae72c7bf12da1b9c254a5d6b5fff58f7dceee93b3bbe2 "$parent" | sha256sum -c --strict
work=$(mktemp -d)
trap 'find "$work" -depth -delete' EXIT
mkdir -p "$work"/{SOURCES,SPECS,SRPMS}
rpm2cpio "$parent" | (cd "$work/SOURCES"; cpio -idm --quiet --no-absolute-filenames)
make -C "$theme" theme-sources outdir="$work/SOURCES"
read -r theme_hash _ < <(sha256sum "$work/SOURCES/uke-plymonth-1.2.0.tar.xz")

awk -v theme_hash="$theme_hash" '
    /^Version: 1[.]0[.]8$/ { print "Version: 1.1.0"; version++; next }
    /^Source1: uke-plymonth-1[.]1[.]0[.]tar[.]xz$/ { print "Source1: uke-plymonth-1.2.0.tar.xz"; source++; next }
    /^Obsoletes: uke-plymonth <= 1[.]1[.]0-3[.]fc46$/ {
        print "Provides: uke-plymonth = 1.2.0-1%{?dist}"
        print "Provides: uke-plymonth%{?_isa} = 1.2.0-1%{?dist}"
        print
        aliases++; next
    }
    /^BuildRequires: tar xz systemd-rpm-macros$/ { print $0 " gettext"; tools++; next }
    /^tar -xf %{SOURCE1}$/ {
        print "echo " theme_hash " %{SOURCE1} | sha256sum -c --strict"
        print; check_source++; next
    }
    /^pushd uke-plymonth-1[.]1[.]0$/ { print "pushd uke-plymonth-1.2.0"; path++; next }
    /^install -Dm755 uke-physical[.]so / {
        print
        print "bash src/plymouth-uke/install-extras.sh \"%{buildroot}\" \"%{_unitdir}\" \"%{_datadir}/locale\""
        install++; next
    }
    /^%check$/ { print "%find_lang uke-plymouth\n"; print; catalogs++; next }
    /^install -Dm644 README[.]md %{buildroot}%{_docdir}\/uke-plymonth\/README[.]md$/ {
        sub(/README[.]md/, "src/plymouth-uke/README.md")
        documentation++
    }
    /^%files$/ { print "%files -f uke-plymouth.lang"; files++; next }
    /^%{_unitdir}\/system-update[.]target[.]d\/50-uke-plymouth[.]conf$/ {
        print
        print "%{_unitdir}/service.d/50-uke-boot-failure.conf"
        print "%{_unitdir}/uke-plymouth-failure@.service"
        print "%dir %{_unitdir}/uke-plymouth-failure@.service.d"
        print "%{_unitdir}/uke-plymouth-failure@.service.d/99-uke-failure-no-recursion.conf"
        units++; next
    }
    /^%changelog$/ {
        print
        print "* Wed Dec 02 2026 Uke contributors - 1.1.0-1"
        print "- Ship the localized Uke Plymouth theme in the existing Core provider."
        print ""
        changelog++; next
    }
    { print }
    END {
        if (version!=1 || source!=1 || aliases!=1 || tools!=1 || check_source!=1 || path!=3 ||
            install!=1 || catalogs!=1 || documentation!=1 || files!=1 || units!=1 || changelog!=1) exit 1
    }
' "$work/SOURCES/uke-core-meta.spec" > "$work/SPECS/uke-core-meta.spec"
rm -- "$work/SOURCES/uke-core-meta.spec" "$work/SOURCES/uke-plymonth-1.1.0.tar.xz"
(
    cd "$work"
    rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
        --define 'use_source_date_epoch_as_buildtime 1' --define '_topdir .' SPECS/uke-core-meta.spec
)
mkdir -p "$output"
install -m644 "$work/SRPMS/uke-core-meta-1.1.0-1.fc46.src.rpm" "$output/"
