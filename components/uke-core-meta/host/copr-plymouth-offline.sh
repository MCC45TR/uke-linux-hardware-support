#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail
export LC_ALL=C

if [[ $# -ne 2 ]]; then
    printf 'Usage: %s CORE_META_1.1.0_WORKER_SRPM OUTPUT_DIRECTORY\n' "$0" >&2
    exit 64
fi
component=$(realpath -e "$(dirname -- "$0")/..")
parent=$(realpath -e -- "$1")
output=$(realpath -m -- "$2")
printf '%s  %s\n' a46ef99f819b7393e6e000ff486d29159e34b1fc563f350cfad40302da9af917 "$parent" | sha256sum -c --strict
work=$(mktemp -d)
trap 'find "$work" -depth -delete' EXIT
mkdir -p "$work"/{SOURCES,SPECS,SRPMS}
rpm2cpio "$parent" | (cd "$work/SOURCES"; cpio -idm --quiet --no-absolute-filenames)
make -C "$component/../uke-desktop-packaging" theme-sources outdir="$work/SOURCES"
read -r old _ < <(sha256sum "$work/SOURCES/uke-plymonth-1.2.0.tar.xz")
read -r updated _ < <(sha256sum "$work/SOURCES/uke-plymonth-1.2.2.tar.xz")

awk -v old="$old" -v updated="$updated" '
    /^Version: 1[.]1[.]0$/ { print "Version: 1.1.2"; version++; next }
    /^Source1: uke-plymonth-1[.]2[.]0[.]tar[.]xz$/ { print "Source1: uke-plymonth-1.2.2.tar.xz"; source++; next }
    /^Provides: uke-plymonth(%{\?_isa})? = 1[.]2[.]0-1%{\?dist}$/ {
        print
        sub(/1[.]2[.]0-1/, "1.2.2-1")
        print; aliases++; next
    }
    /^BuildRequires: tar xz systemd-rpm-macros gettext$/ { print $0 " systemd"; tools++; next }
    $1 == "echo" && $2 == old && $3 == "%{SOURCE1}" {
        print "echo " updated " %{SOURCE1} | sha256sum -c --strict"
        checksum++; next
    }
    /^pushd uke-plymonth-1[.]2[.]0$/ { print "pushd uke-plymonth-1.2.2"; path++; next }
    /^install -d %{buildroot}%{_unitdir}\/system-update[.]target[.]d$/ {
        getline; if ($0 !~ /^cat >.*system-update/) exit 1
        getline; if ($0 != "[Unit]") exit 1
        getline; if ($0 != "Wants=plymouth-start.service") exit 1
        getline; if ($0 != "After=plymouth-start.service") exit 1
        getline; if ($0 != "EOF") exit 1
        dropin++; next
    }
    /^nm -D uke-physical[.]so / {
        print
        print "bash tests/plymouth-offline.sh \"%{buildroot}%{_unitdir}\""
        check++; next
    }
    /^%{_unitdir}\/system-update[.]target[.]d\/50-uke-plymouth[.]conf$/ {
        print
        print "%{_unitdir}/uke-plymouth-offline.service"
        print "%{_unitdir}/uke-plymouth-offline-recover.service"
        files++; next
    }
    /^%changelog$/ {
        print
        print "* Thu Dec 03 2026 Uke contributors - 1.1.2-1"
        print "- Start the offline update splash before transaction providers and restore it once after a crash."
        print ""
        changelog++; next
    }
    { print }
    END {
        if (version!=1 || source!=1 || aliases!=2 || tools!=1 || checksum!=1 ||
            path!=3 || dropin!=1 || check!=1 || files!=1 || changelog!=1) exit 1
    }
' "$work/SOURCES/uke-core-meta.spec" >"$work/SPECS/uke-core-meta.spec"
unlink "$work/SOURCES/uke-core-meta.spec"
unlink "$work/SOURCES/uke-plymonth-1.2.0.tar.xz"
(
    cd "$work"
    rpmbuild -bs --nodeps --target aarch64 --define 'dist .fc46' --define '_buildhost uke-builder' \
        --define 'use_source_date_epoch_as_buildtime 1' --define '_topdir .' SPECS/uke-core-meta.spec
)
mkdir -p "$output"
install -m644 "$work/SRPMS/uke-core-meta-1.1.2-1.fc46.src.rpm" "$output/"
