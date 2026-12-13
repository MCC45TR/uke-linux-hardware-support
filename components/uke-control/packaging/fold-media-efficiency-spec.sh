#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail

if [[ $# != 4 || ! $2 =~ ^[0-9a-f]{64}$ || ! $3 =~ ^[0-9a-f]{64}$ || ! $4 =~ ^[0-9a-f]{64}$ ]]; then
    printf 'Usage: %s CONTROL_SPEC CONTROL_SPEC_SHA256 RUST_ARCHIVE_SHA256 MEDIA_ARCHIVE_SHA256\n' "$0" >&2
    exit 64
fi
printf '%s  %s\n' "$2" "$1" | sha256sum --strict --quiet -c -

awk -v rust="$3" -v media="$4" '
    $0 == "%global uke_control_version 2.22.0" {
        print "%global uke_control_version 2.23.0";
        version++;
        next;
    }
    $0 == "Source144: ukectl-rust-startup.tar.xz" {
        print;
        print "Source310: uke-media-efficiency.tar.xz";
        print "BuildRequires: cmake qt6-qtbase-devel kf6-kidletime-devel";
        print "BuildRequires: pkgconfig(gstreamer-1.0)";
        print "Recommends: (mpv if plasma-workspace)";
        print "Recommends: (pipewire-gstreamer if plasma-workspace)";
        source++;
        next;
    }
    $1 == "echo" && $3 == "\"%{SOURCE144}\"" && $4 == "|" {
        sub($2, rust);
        rust_source++;
    }
    $0 == "%prep" {
        print;
        print "echo " media " \"%{SOURCE310}\" | sha256sum -c --strict";
        print "install -d %{_builddir}/uke-media-efficiency";
        print "tar -xJf %{SOURCE310} -C %{_builddir}/uke-media-efficiency";
        prep++;
        next;
    }
    $0 == "%build" {
        print;
        print "for feature in content-refresh iris-record; do";
        print "  path=%{_builddir}/uke-media-efficiency";
        print "  CXXFLAGS=\"%{build_cxxflags}\" LDFLAGS=\"%{build_ldflags}\" cmake -S \"$path/$feature\" -B \"$path/out-$feature\" -DCMAKE_BUILD_TYPE=RelWithDebInfo";
        print "  cmake --build \"$path/out-$feature\" --parallel \"%{_smp_build_ncpus}\"";
        print "done";
        build++;
        next;
    }
    $0 == "%install" {
        print;
        print "for feature in content-refresh iris-record; do";
        print "  install -Dm755 %{_builddir}/uke-media-efficiency/out-$feature/uke-$feature %{buildroot}%{_libexecdir}/uke-control/uke-$feature";
        print "done";
        install++;
        next;
    }
    $0 == "%check" {
        print;
        print "ctest --test-dir %{_builddir}/uke-media-efficiency/out-content-refresh --output-on-failure";
        check++;
        next;
    }
    $0 == "%files" {
        print;
        print "%{_libexecdir}/uke-control/uke-content-refresh";
        print "%{_libexecdir}/uke-control/uke-iris-record";
        files++;
        next;
    }
    $0 == "%changelog" {
        print;
        print "* Sun Nov 29 2026 Uke Linux - 2.23.0-1";
        print "- Add playback and idle refresh policy and a portal Iris recorder.";
        print "";
        changelog++;
        next;
    }
    { print; }
    END {
        if (version != 1 || source != 1 || rust_source != 1 || prep != 1 || build != 1 ||
            install != 1 || check != 1 || files != 1 || changelog != 1)
            exit 2;
    }
' "$1"
