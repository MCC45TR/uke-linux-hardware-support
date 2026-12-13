#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail

if [[ $# != 3 || ! $2 =~ ^[0-9a-f]{64}$ || ! $3 =~ ^[0-9a-f]{64}$ ]]; then
    printf 'Usage: %s UKE_CONTROL_PARENT_SPEC RUST_SHA256 DELEGATION_SHA256\n' "$0" >&2
    exit 64
fi

parent=$1
checksum=$(sha256sum < "$parent")
case ${checksum%% *} in
    feed4f0bfbd361b8c5606fd61c546298080a035492a63e98bd68bb6cc7ef13c8|\
    91e8f340cf50fe45891bb7f24680c81c463343394633ec221380a2d445c25677)
        rust_source=144
        ;;
    08cf12c146e40bb4a8651bbb03418dd2b8d48927628f8e8a2a2f1a775619643f)
        rust_source=143
        ;;
    *)
        printf 'The parent does not match a reviewed Uke Control 2.18.0 spec\n' >&2
        exit 1
        ;;
esac

awk -v rust_hash="$2" -v delegation_hash="$3" -v rust_source="$rust_source" '
    BEGIN {
        rust = "%{SOURCE" rust_source "}";
        source_tag = "Source" (rust_source + 1) ":";
        overlay = "%{SOURCE" (rust_source + 1) "}";
        directory = "%{_builddir}/ukectl-delegation";
    }
    /^%global uke_control_version 2\.18\.0$/ {
        print "%global uke_control_version 2.19.0";
        version++;
        next;
    }
    $1 == source_tag { invalid = 1; }
    $0 == "Source" rust_source ": ukectl-rust-startup.tar.xz" {
        print;
        print source_tag " ukectl-delegation.tar.xz";
        source++;
        next;
    }
    /^%prep$/ {
        print;
        print "echo " delegation_hash "  \"" overlay "\" | sha256sum -c --strict";
        print "mkdir -p \"" directory "\"";
        print "tar -xJf \"" overlay "\" -C \"" directory "\"";
        prep++;
        next;
    }
    $1 == "echo" && $3 == "\"" rust "\"" && $4 == "|" {
        $2 = rust_hash;
        archive++;
    }
    /^# Build the public Rust command and startup helper, then run the capacity fixture\.$/ {
        print "bash \"" directory "/prepare-build.sh\" .";
        print "/usr/bin/make -O -j\"${RPM_BUILD_NCPUS}\" -f Makefile -f build/ukectl-delegation.mk build/uke-control-delegated";
        build++;
    }
    /^install -Dm755 build\/uke-control %\{buildroot\}\/usr\/bin\/uke-control$/ {
        sub(/build\/uke-control /, "build/uke-control-delegated ");
        install++;
    }
    /^%check$/ { checking = 1; }
    checking && /^artifact=%\{buildroot\}\/usr\/bin\/uke-control$/ {
        sub(/\/uke-control$/, "/ukectl");
        artifact_checks++;
    }
    checking && /%\{buildroot\}\/usr\/bin\/uke-control (firmware cdsp-probe|setup-cdc apply --json) 2>&1/ {
        sub(/\/usr\/bin\/uke-control /, "/usr/bin/ukectl ");
        privilege_checks++;
    }
    /^bash tests\/check-installed-cli\.sh %\{buildroot\} %\{uke_control_version\}$/ {
        print "mapfile -t legacy < <(find \"%{_builddir}/uke-control-2.8.1/work\" -type f -path \"*/build/uke-control\")";
        print "test ${#legacy[@]} = 1";
        print $0 " \"${legacy[0]}\"";
        check++;
        next;
    }
    /^%changelog$/ {
        print;
        print "* Sun Nov 29 2026 Uke Linux - 2.19.0-1";
        print "- Route Uke Control operational commands through ukectl.";
        print "";
        changelog++;
        next;
    }
    { print; }
    END {
        if (invalid || version != 1 || source != 1 || prep != 1 || archive != 1 ||
            build != 1 || install != 1 || check != 1 || changelog != 1 ||
            artifact_checks != 2 || privilege_checks != 2) {
            print "The 2.18.0 packaging layout differs from the reviewed parent" > "/dev/stderr";
            exit 1;
        }
    }
' "$parent"
