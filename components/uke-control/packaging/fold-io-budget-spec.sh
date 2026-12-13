#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail

if [[ $# != 5 || ! $2 =~ ^[0-9a-f]{64}$ || ! $3 =~ ^[0-9a-f]{64}$ || ! $5 =~ ^[0-9a-f]{64}$ ]]; then
    printf 'Usage: %s PARENT_SPEC PARENT_SHA256 RUST_ARCHIVE_SHA256 COLDPLUG_SPEC COLDPLUG_SHA256\n' "$0" >&2
    exit 64
fi

parent=$1
coldplug=$4
printf '%s  %s\n' "$2" "$parent" "$5" "$coldplug" | sha256sum --strict --quiet -c -

awk -v digest="$3" '
    BEGIN {
        anchor = "%systemd_post uke-ssc-cache.service uke-ssc-root.service uke-ssc-sensors.service";
    }
    FNR == NR {
        if ($0 == "# Coldplug supplies already present when the package installs their systemd aliases.") {
            in_coldplug = 1;
            coldplug_starts++;
        }
        if ($0 == anchor && in_coldplug) {
            in_coldplug = 0;
            coldplug_ends++;
        }
        if (in_coldplug) coldplug[++lines] = $0;
        next;
    }
    $0 == "%global uke_control_version 2.19.0" {
        print "%global uke_control_version 2.20.0";
        version++;
        next;
    }
    $1 ~ /^Source[0-9]+:$/ && $2 == "ukectl-rust-startup.tar.xz" {
        rust = "%{" toupper(substr($1,1,length($1)-1)) "}";
        sources++;
    }
    $1 == "echo" && $3 == "\"" rust "\"" && $4 == "|" {
        $2 = digest;
        archives++;
    }
    /^install -Dm755 .*\/ukectl-cli %\{buildroot\}\/usr\/bin\/ukectl$/ {
        print;
        print "install -Dm644 %{_builddir}/ukectl/packaging/uke-background.slice %{buildroot}%{_unitdir}/uke-background.slice";
        print "install -Dm644 %{_builddir}/ukectl/packaging/uke-background.slice %{buildroot}%{_userunitdir}/uke-background.slice";
        print "install -Dm644 %{_builddir}/ukectl/packaging/60-uke-background-io.conf %{buildroot}%{_unitdir}/user@.service.d/60-uke-background-io.conf";
        installs++;
        next;
    }
    /^\/usr\/bin\/ukectl$/ {
        print;
        print "%{_unitdir}/uke-background.slice";
        print "%{_userunitdir}/uke-background.slice";
        print "%{_unitdir}/user@.service.d/60-uke-background-io.conf";
        ownership++;
        next;
    }
    /^bash tests\/check-installed-cli\.sh / {
        print;
        print "cmp %{buildroot}%{_unitdir}/uke-background.slice %{buildroot}%{_userunitdir}/uke-background.slice";
        print "io_verify_runtime=$(mktemp -d \"$PWD/systemd-verify.XXXXXX\")";
        print "env -u DBUS_SESSION_BUS_ADDRESS XDG_RUNTIME_DIR=\"$io_verify_runtime\" systemd-analyze --user --man=no verify %{buildroot}%{_unitdir}/uke-background.slice";
        print "grep -Fx Delegate=io %{buildroot}%{_unitdir}/user@.service.d/60-uke-background-io.conf";
        checks++;
        next;
    }
    $0 == anchor {
        for (line = 1; line <= lines; line++) print coldplug[line];
        postinstalls++;
    }
    /^%changelog$/ {
        print;
        print "* Sun Nov 29 2026 Uke Linux - 2.20.0-1";
        print "- Add the background storage I/O budget command.";
        print "";
        changelog++;
        next;
    }
    { print; }
    END {
        if (version != 1 || sources != 1 || archives != 1 ||
            installs != 1 || ownership != 1 || checks != 1 || changelog != 1 ||
            coldplug_starts != 1 || coldplug_ends != 1 || postinstalls != 1 || lines != 11) {
            print "The packaging layout differs from reviewed Uke Control 2.19.0" > "/dev/stderr";
            exit 1;
        }
    }
' "$coldplug" "$parent"
