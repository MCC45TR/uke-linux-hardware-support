#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail

if [[ $# != 4 || ! $2 =~ ^[0-9a-f]{64}$ || ! $3 =~ ^[0-9a-f]{64}$ || ! $4 =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    printf 'Usage: %s INTEGRATED_SPEC EXPECTED_SHA256 RUST_SHA256 NEW_VERSION\n' "$0" >&2
    exit 64
fi
printf '%s  %s\n' "$2" "$1" | sha256sum --check --strict --quiet

awk -v digest="$3" -v release="$4" '
    /^%global uke_control_version [0-9]+\.[0-9]+\.[0-9]+$/ {
        print "%global uke_control_version " release;
        version++;
        next;
    }
    $0 == "BuildRequires: crate(serde_json/float_roundtrip)" {
        print;
        print "BuildRequires: crate(wayland-client/default) crate(wayland-protocols/client) crate(wayland-protocols/staging)";
        print "BuildRequires: crate(ashpd/default) crate(ashpd/screencast) crate(gstreamer/default) crate(serde/derive)";
        print "BuildRequires: crate(tokio/macros) crate(tokio/net) crate(tokio/rt) crate(tokio/time)";
        wayland++;
        next;
    }
    $0 == "Source310: uke-media-efficiency.tar.xz" { media_source++; next; }
    $0 == "BuildRequires: cmake qt6-qtbase-devel kf6-kidletime-devel" { print "BuildRequires: cmake"; media_qt++; next; }
    $1 == "echo" && $3 == "\"%{SOURCE310}\"" && $4 == "|" { media_prep++; next; }
    $0 == "install -d %{_builddir}/uke-media-efficiency" ||
        $0 == "tar -xJf %{SOURCE310} -C %{_builddir}/uke-media-efficiency" { media_prep++; next; }
    $0 == "for feature in content-refresh iris-record; do" { media_loop++; drop_media = 1; next; }
    drop_media && $0 == "done" { drop_media = 0; next; }
    drop_media { next; }
    $0 == "ctest --test-dir %{_builddir}/uke-media-efficiency/out-content-refresh --output-on-failure" { media_test++; next; }
    $0 == "Provides: uke-control-tui = %{version}-%{release}" {
        print "Provides: ukectl = %{version}-%{release}";
        print "Provides: ukectl%{?_isa} = %{version}-%{release}";
        cli_provides++;
    }
    $0 == "Requires: /usr/bin/dnf5" {
        print "Requires: /usr/bin/dnf5 /usr/bin/curl /usr/bin/gpg /usr/bin/rpmkeys";
        dnf_requires++;
        next;
    }
    $0 == "install -Dm755 build/uke-control-packages %{buildroot}/usr/libexec/uke-control/packages" {
        print "ln -s ../../bin/uke-control %{buildroot}/usr/libexec/uke-control/packages";
        packages++;
        next;
    }
    /^legacy_library_dir=\$\{legacy\[0\]%\/\*\}$/ ||
        /^test -s "\$legacy_library_dir\/libuke-control.so.0"$/ ||
        /^LD_LIBRARY_PATH="\$legacy_library_dir\$\{LD_LIBRARY_PATH:\+:\$LD_LIBRARY_PATH\}" \\$/ {
        old_comparator_env++;
        next;
    }
    $0 == "install -Dm755 build/layout-manager %{buildroot}/usr/libexec/uke-control/layout-manager" {
        print "install -Dm755 %{_builddir}/ukectl/target/release/layout-manager %{buildroot}/usr/libexec/uke-control/layout-manager";
        print "ln -s ../../bin/uke-control %{buildroot}%{_libexecdir}/uke-control/uke-content-refresh";
        print "ln -s ../../bin/uke-control %{buildroot}%{_libexecdir}/uke-control/uke-iris-record";
        layout++;
        next;
    }
    /^install -Dm755 build\/(uke-control-tests|ssc-discovery|ssc-sample) %\{buildroot\}\/usr\/libexec\/uke-control\// {
        print "ln -s ../../bin/uke-control " $4;
        diagnostics++;
        next;
    }
    $0 == "Requires: uke-control-client%{?_isa} = %{version}-%{release}" {
        sdk_dep++;
        next;
    }
    /^Provides: uke-control-client(%\{\?_isa\})? = / {
        sdk_provides++;
        next;
    }
    $0 == "Obsoletes: uke-control-client < %{version}-%{release}" {
        print;
        print "Obsoletes: uke-control-client-devel < %{version}-%{release}";
        obsolete++;
        next;
    }
    $0 == "%package -n uke-control-client-devel" { sdk_header++; drop_header = 1; next }
    drop_header && /^%prep$/ { drop_header = 0 }
    drop_header {
        if ($0 == "%description -n uke-control-client-devel") sdk_description++;
        next;
    }
    $0 == "%files -n uke-control-client-devel" { sdk_files++; drop_files = 1; next }
    drop_files && /^%changelog$/ { drop_files = 0 }
    drop_files { next }
    /^install -Dm755 build\/libuke-control-client.so.1 / ||
        /^ln -s libuke-control-client.so.1 / ||
        /^install -Dm644 (src\/client.hpp|build\/uke-control-client.pc) / ||
        /^install -Dm644 "\$contract\/frontend.hpp" / {
        sdk_install++;
        next;
    }
    $0 == "%{_libdir}/libuke-control-client.so.1" { sdk_runtime++; next }
    $1 == "echo" && $3 == "\"%{SOURCE144}\"" && $4 == "|" {
        sub($2, digest);
        rust_archive++;
    }
    /bc0a23c65c93de2454126f5a3c3d1d1e936e653dfbc070c9bed14071f7155061 packaging\/check-motion-integration.sh/ {
        sub(/bc0a23c65c93de2454126f5a3c3d1d1e936e653dfbc070c9bed14071f7155061/,
            "c1ba07bf2b3064bf8c2a866197a9aee4cc3dbd08421dc4ada0a15a329806daa5");
        motion_rpm_check++;
    }
    /^%changelog$/ {
        print;
        print "* Mon Nov 30 2026 Uke Linux - " release "-1";
        print "- Provide the Rust CLI and terminal interface in one Uke Control RPM.";
        print "- Consolidate the layout, shutdown and diagnostics commands into the Rust runtime.";
        print "- Retain content refresh and Iris screen recording through the existing desktop interfaces.";
        print "- Retire the C++ client SDK after migrating graphical consumers to the frontend command protocol.";
        print "";
        changelog++;
        next;
    }
    { print }
    END {
        if (version != 1 || wayland != 1 || cli_provides != 1 || layout != 1 || diagnostics != 3 ||
            dnf_requires != 1 || packages != 1 || old_comparator_env != 3 ||
            media_source != 1 || media_qt != 1 || media_prep != 3 || media_loop != 2 || media_test != 1 || drop_media ||
            sdk_dep != 2 || sdk_provides != 2 || obsolete != 1 ||
            sdk_header != 1 || sdk_description != 1 || sdk_files != 1 || sdk_install != 5 ||
            sdk_runtime != 1 || rust_archive != 1 || motion_rpm_check != 1 ||
            changelog != 1 || drop_header || drop_files) {
            print "The installed C++ SDK differs from the reviewed integrated RPM" > "/dev/stderr";
            exit 1;
        }
    }
' "$1"
