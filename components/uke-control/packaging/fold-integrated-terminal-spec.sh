#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail

if [[ $# != 3 || ! $2 =~ ^[0-9a-f]{64}$ || ! $3 =~ ^[0-9a-f]{64}$ ]]; then
    printf 'Usage: %s NATIVE_SPEC NATIVE_SPEC_SHA256 RUST_ARCHIVE_SHA256\n' "$0" >&2
    exit 64
fi
printf '%s  %s\n' "$2" "$1" | sha256sum --strict --quiet -c -

awk -v rust="$3" '
    $0 == "%global uke_control_version 2.21.1" {
        print "%global uke_control_version 2.22.0";
        version++;
        next;
    }
    $0 == "Requires: libdnf5 >= 5.4.6.0" {
        print;
        print "Requires: /usr/bin/dnf5 /usr/bin/curl /usr/bin/gpg /usr/bin/rpmkeys";
        dnf++;
        next;
    }
    $0 == "Provides: uke-control-tui = %{version}-%{release}" {
        print "Provides: ukectl = %{version}-%{release}";
        print "Provides: ukectl%{?_isa} = %{version}-%{release}";
        cli_provides++;
    }
    $0 ~ /^BuildRequires: .*crate\(serde_json\/preserve_order\)/ {
        print;
        print "BuildRequires: crate(serde_json/float_roundtrip)";
        print "BuildRequires: crate(wayland-client/default) crate(wayland-protocols/client)";
        rust_floats++;
        next;
    }
    $1 == "echo" && $3 == "\"%{SOURCE144}\"" && $4 == "|" {
        sub($2, rust);
        rust_source++;
    }
    $0 == "cd %{_builddir}/ukectl" && in_build && !led_abi {
        print "\"$CC\" $CFLAGS -std=c11 -UNDEBUG -Wall -Wextra -Werror -I \"$PWD/shared\" %{_builddir}/ukectl/tests/led-broker-abi.c $LDFLAGS -lsystemd -o %{_builddir}/ukectl/led-broker-abi";
        print "%{_builddir}/ukectl/led-broker-abi";
        led_abi++;
    }
    /^%build$/ { in_build = 1; }
    /^%install$/ { in_build = 0; }
    $0 == "install -Dm755 %{_builddir}/ukectl/target/release/ukectl-cli %{buildroot}/usr/bin/ukectl" {
        print "install -Dm755 %{_builddir}/ukectl/target/release/ukectl-cli %{buildroot}/usr/bin/uke-control";
        entry++;
        next;
    }
    $0 == "ln -s ukectl %{buildroot}/usr/bin/uke-control" {
        print "ln -s uke-control %{buildroot}/usr/bin/ukectl";
        ctl_alias++;
        next;
    }
    $0 == "install -Dm755 %{_builddir}/ukectl/target/release/uke-control-tui %{buildroot}/usr/bin/uke-control-tui" {
        print "ln -s uke-control %{buildroot}/usr/bin/uke-control-tui";
        tui_alias++;
        next;
    }
    $0 == "install -Dm755 build/resize-system %{buildroot}/usr/libexec/uke-control/resize-system" {
        print "install -Dm755 %{_builddir}/ukectl/target/release/resize-system %{buildroot}/usr/libexec/uke-control/resize-system";
        resize_install++;
        next;
    }
    $0 == "install -Dm755 build/layout-manager %{buildroot}/usr/libexec/uke-control/layout-manager" {
        print "install -Dm755 %{_builddir}/ukectl/target/release/layout-manager %{buildroot}/usr/libexec/uke-control/layout-manager";
        layout_install++;
        next;
    }
    /^install -Dm755 build\/(uke-control-tests|ssc-discovery|ssc-sample) %\{buildroot\}\/usr\/libexec\/uke-control\// {
        print "ln -s ../../bin/uke-control " $4;
        diagnostics_alias++;
        next;
    }
    $0 == "install -Dm755 build/uke-control-packages %{buildroot}/usr/libexec/uke-control/packages" {
        print "ln -s ../../bin/uke-control %{buildroot}/usr/libexec/uke-control/packages";
        packages_install++;
        next;
    }
    $0 == "install -Dm755 build/uke-control-rgb %{buildroot}/usr/libexec/uke-control/rgb-led" {
        print "install -Dm755 %{_builddir}/ukectl/target/release/led-broker %{buildroot}/usr/libexec/uke-control/rgb-led";
        rgb_install++;
        next;
    }
    $0 == "install -Dm755 build/torch-access %{buildroot}/usr/libexec/uke-control/torch-access" {
        print "install -Dm755 %{_builddir}/ukectl/target/release/torch-access %{buildroot}/usr/libexec/uke-control/torch-access";
        torch_install++;
        next;
    }
    $0 == "install -Dm755 build/libuke-control.so.0 %{buildroot}/usr/lib64/libuke-control.so.0" ||
        $0 == "/usr/lib64/libuke-control.so.0" {
        old_backend++;
        next;
    }
    /^install -Dm644 src\/(backend|charge-policy|front-color|desktop|vrr)\.hpp %\{buildroot\}\/usr\/include\/uke-control\// {
        old_backend_headers++;
        next;
    }
    $0 == "install -Dm755 %{_builddir}/uke-control-brightness/brightness-curve %{buildroot}/usr/libexec/uke-control/brightness-curve" {
        print "install -Dm755 %{_builddir}/ukectl/target/release/brightness-curve %{buildroot}/usr/libexec/uke-control/brightness-curve";
        brightness_install++;
        next;
    }
    $0 == "install -Dm755 \"$package_root/build/update-status\" %{buildroot}%{_libexecdir}/uke-control/update-status" {
        print "install -Dm755 %{_builddir}/ukectl/target/release/update-status %{buildroot}%{_libexecdir}/uke-control/update-status";
        status_install++;
        next;
    }
    $0 == "install -Dm755 \"$package_root/build/set-slot\" %{buildroot}%{_libexecdir}/uke-control/set-slot" {
        print "install -Dm755 %{_builddir}/ukectl/target/release/set-slot %{buildroot}%{_libexecdir}/uke-control/set-slot";
        slot_install++;
        next;
    }
    $0 == "test ! -L %{buildroot}/usr/bin/ukectl" {
        print "test ! -L %{buildroot}/usr/bin/uke-control";
        entry_check++;
        next;
    }
    $0 == "UKE_TUI_INSTALLED=%{buildroot}/usr/bin/uke-control-tui cargo test --offline --target-dir target" {
        print "UKE_RESIZE_TEST_F2FS=1 UKE_CONTROL_INSTALLED=%{buildroot}/usr/bin/uke-control cargo test --offline --target-dir target";
        terminal_check++;
        next;
    }
    /^bash tests\/check-installed-cli\.sh .* --native-entry$/ {
        sub(/--native-entry$/, "--integrated-terminal");
        cli_check++;
    }
    /^%changelog$/ {
        print;
        print "* Sun Nov 29 2026 Uke Linux - 2.22.0-1";
        print "- Build the terminal interface into the Uke Control executable.";
        print "- Keep ukectl and the legacy terminal command as aliases in the same runtime RPM.";
        print "- Use the Rust helper for guarded offline F2FS maintenance.";
        print "- Implement the confined RGB and flashlight services in Rust.";
        print "- Retire their internal C++ backend library from the runtime RPM.";
        print "- Preserve existing display settings when importing or restoring a brightness curve in Rust.";
        print "- Observe kernel and slot identity in Rust and keep slot selection with the guarded kernel updater.";
        print "- Review Fedora DNF5 transactions and retain the Uke package operation journal in Rust.";
        print "- Run the guarded userdata boot layout and shutdown worker in Rust.";
        print "- Integrate native display, Wayland and sensor diagnostics in the main executable.";
        print "";
        changelog++;
        next;
    }
    { print; }
    END {
        if (version != 1 || rust_source != 1 || entry != 1 || ctl_alias != 1 || tui_alias != 1 ||
            resize_install != 1 || layout_install != 1 || diagnostics_alias != 3 || packages_install != 1 || rgb_install != 1 || torch_install != 1 || led_abi != 1 ||
            brightness_install != 1 || rust_floats != 1 || status_install != 1 || slot_install != 1 ||
            old_backend != 2 || old_backend_headers != 5 ||
            entry_check != 1 || terminal_check != 1 || cli_check != 1 ||
            dnf != 1 || cli_provides != 1 || changelog != 1) {
            print "The packaging layout differs from reviewed Uke Control 2.21.1" > "/dev/stderr";
            exit 1;
        }
    }
' "$1"
