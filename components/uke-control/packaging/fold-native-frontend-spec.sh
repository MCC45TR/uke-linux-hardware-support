#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail

if [[ $# != 4 || ! $2 =~ ^[0-9a-f]{64}$ || ! $3 =~ ^[0-9a-f]{64}$ || ! $4 =~ ^[0-9a-f]{64}$ ]]; then
    printf 'Usage: %s NATIVE_SPEC NATIVE_SPEC_SHA256 RUST_ARCHIVE_SHA256 CDSP_ARCHIVE_SHA256\n' "$0" >&2
    exit 64
fi
printf '%s  %s\n' "$2" "$1" | sha256sum --strict --quiet -c -

awk -v rust="$3" -v cdsp="$4" '
    $0 == "%global uke_control_version 2.21.0" {
        print "%global uke_control_version 2.21.1";
        version++;
        next;
    }
    $1 == "echo" && $3 == "\"%{SOURCE144}\"" && $4 == "|" {
        sub($2, rust);
        rust_source++;
    }
    $1 == "printf" && $5 == "%{SOURCE102}" && $6 == "|" {
        sub($4, cdsp);
        cdsp_source++;
    }
    $0 == "install -Dm755 \"$contract/frontend-request\" %{buildroot}%{_libexecdir}/uke-control/frontend-request" {
        print "install -Dm755 %{_builddir}/ukectl/target/release/frontend-request %{buildroot}%{_libexecdir}/uke-control/frontend-request";
        frontend_install++;
        next;
    }
    $0 == "grep -F \047read-only query interface\047 \"$contract/captured-read-refusal\"" {
        print;
        print "frontend=%{buildroot}%{_libexecdir}/uke-control/frontend-request";
        print "readelf -h \"$frontend\" | grep -F AArch64";
        print "if readelf -d \"$frontend\" | grep -Eq \047libuke-control|libstdc[+][+]\047; then exit 1; fi";
        print "cmp <(\"$contract/frontend-request\" --help) <(\"$frontend\" --help)";
        print "frontend_status=0";
        print "\"$frontend\" status > \"$contract/native-captured-read-refusal\" 2>&1 || frontend_status=$?";
        print "test \"$frontend_status\" = 64";
        print "cmp \"$contract/captured-read-refusal\" \"$contract/native-captured-read-refusal\"";
        frontend_check++;
        next;
    }
    /^%changelog$/ {
        print;
        print "* Sun Nov 29 2026 Uke Linux - 2.21.1-1";
        print "- Keep reviewed graphical terminal requests on the native Rust action client.";
        print "- Admit verified idle firmware preparation on the signed Fedora restore kernel.";
        print "";
        changelog++;
        next;
    }
    { print; }
    END {
        if (version != 1 || rust_source != 1 || cdsp_source != 1 || frontend_install != 1 ||
            frontend_check != 1 || changelog != 1) {
            print "The packaging layout differs from reviewed Uke Control 2.21.0" > "/dev/stderr";
            exit 1;
        }
    }
' "$1"
