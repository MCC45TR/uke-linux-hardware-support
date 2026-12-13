#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail

if [[ $# != 3 || ! $2 =~ ^[0-9a-f]{64}$ || ! $3 =~ ^[0-9a-f]{64}$ ]]; then
    printf 'Usage: %s PARENT_SPEC PARENT_SHA256 RUST_ARCHIVE_SHA256\n' "$0" >&2
    exit 64
fi
printf '%s  %s\n' "$2" "$1" | sha256sum --strict --quiet -c -

awk -v digest="$3" '
    $0 == "%global uke_control_version 2.20.0" {
        print "%global uke_control_version 2.21.0";
        version++;
        next;
    }
    $0 == "BuildRequires: pkgconfig(ncursesw)" {
        print "BuildRequires: pkgconfig(ncursesw) ncurses-base";
        terminfo++;
        next;
    }
    $0 == "Source145: ukectl-delegation.tar.xz" {
        retired_source++;
        next;
    }
    $1 == "echo" && $3 == "\"%{SOURCE144}\"" && $4 == "|" {
        $2 = digest;
        archive++;
    }
    ($1 == "echo" && $3 == "\"%{SOURCE145}\"" && $4 == "|") ||
    $0 == "mkdir -p \"%{_builddir}/ukectl-delegation\"" ||
    $0 == "tar -xJf \"%{SOURCE145}\" -C \"%{_builddir}/ukectl-delegation\"" {
        retired_prep++;
        next;
    }
    /^bash "%\{_builddir\}\/ukectl-delegation\/prepare-build\.sh" \.$/ ||
    /^\/usr\/bin\/make .* -f build\/ukectl-delegation\.mk build\/uke-control-delegated$/ {
        retired_build++;
        next;
    }
    $0 == "# Build the public Rust command and startup helper, then run the capacity fixture." {
        print "# Build the Rust commands, terminal and startup helper, then run the capacity fixture.";
        next;
    }
    $0 == "install -Dm755 build/uke-control-delegated %{buildroot}/usr/bin/uke-control" {
        retired_install++;
        next;
    }
    $0 == "install -Dm755 %{_builddir}/ukectl/target/release/ukectl-cli %{buildroot}/usr/bin/ukectl" {
        print;
        print "ln -s ukectl %{buildroot}/usr/bin/uke-control";
        cli++;
        next;
    }
    $0 == "install -Dm755 build/uke-control-tui %{buildroot}/usr/bin/uke-control-tui" {
        print "install -Dm755 %{_builddir}/ukectl/target/release/uke-control-tui %{buildroot}/usr/bin/uke-control-tui";
        tui++;
        next;
    }
    $0 == "cargo test --offline --target-dir target" {
        print "UKE_TUI_INSTALLED=%{buildroot}/usr/bin/uke-control-tui cargo test --offline --target-dir target";
        terminal_test++;
        next;
    }
    /^bash tests\/check-installed-cli\.sh / {
        print $0 " --native-entry";
        cli_test++;
        next;
    }
    $0 == "systemd-analyze --man=no verify %{buildroot}%{_unitdir}/uke-background.slice" {
        print "runtime=$(mktemp -d)";
        print "trap \047rm -r -- \"$runtime\"\047 EXIT";
        print "XDG_RUNTIME_DIR=\"$runtime\" systemd-analyze --user --recursive-errors=yes --man=no verify %{buildroot}%{_userunitdir}/uke-background.slice";
        io_test++;
        next;
    }
    /^%changelog$/ {
        print;
        print "* Sun Nov 29 2026 Uke Linux - 2.21.0-1";
        print "- Run the Uke Control command and terminal interface in Rust.";
        print "- Validate the shared background I/O slice in an unprivileged build environment.";
        print "";
        changelog++;
        next;
    }
    { print; }
    END {
        if (version != 1 || terminfo != 1 || retired_source != 1 || archive != 1 ||
            retired_prep != 3 || retired_build != 2 || retired_install != 1 || cli != 1 ||
            tui != 1 || terminal_test != 1 || cli_test != 1 || io_test != 1 || changelog != 1) {
            print "The packaging layout differs from reviewed Uke Control 2.20.0" > "/dev/stderr";
            exit 1;
        }
    }
' "$1"
