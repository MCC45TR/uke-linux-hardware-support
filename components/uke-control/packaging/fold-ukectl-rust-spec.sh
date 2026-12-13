#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail

if [[ $# != 2 || ! $2 =~ ^[0-9a-f]{64}$ ]]; then
    printf 'Usage: %s UKE_CONTROL_PARENT_SPEC RUST_SOURCE_SHA256\n' "$0" >&2
    exit 64
fi

parent=$1
source_digest=$2
parent_checksum=$(sha256sum < "$parent")
case ${parent_checksum%% *} in
    6c9c0c5abb43ea086a87b65e541cd2647c3eb8eb95d6018cb0b70f048215b010)
        parent_version=2.17.4
        ;;
    1564c1dd5184732a8d57b88513d512b0957ccf52e212028bbb1b17d5ed66d3d2)
        parent_version=2.17.5
        ;;
    445e86a2825e31fccde3edd606b92210994ff542789005e65a81317f00f7ad15)
        parent_version=2.17.6
        ;;
    *)
        printf 'Use a reviewed Uke Unstable 2.17.4, 2.17.5 or 2.17.6 parent spec\n' >&2
        exit 1
        ;;
esac
if [[ $parent_version == 2.17.4 ]]; then
    anchor='Source142: uke-offline-target-v1.tar.xz'
    rust_source=143
else
    anchor='Source143: uke-control-startup-2.17.5.tar.xz'
    rust_source=144
fi

awk -v digest="$source_digest" -v parent_version="$parent_version" \
    -v anchor="$anchor" -v rust_source="$rust_source" '
    BEGIN {
        split(parent_version, version, ".");
        version_pattern = version[1] "\\." version[2] "\\." version[3];
    }
    $0 == "%global uke_control_version " parent_version {
        print "%global uke_control_version 2.18.0";
        versions++;
        next;
    }
    $1 == "Source" rust_source ":" { duplicate_source = 1; }
    $0 == anchor {
        print;
        print "Source" rust_source ": ukectl-rust-startup.tar.xz";
        print "BuildRequires: cargo-rpm-macros";
        print "BuildRequires: crate(libc/default)";
        print "BuildRequires: crate(serde/default) crate(serde_json/default) crate(serde_json/preserve_order)";
        sources++;
        next;
    }
    /^%prep$/ {
        print;
        print "("
        print "cd %{_builddir}";
        print "echo " digest "  \"%{SOURCE" rust_source "}\" | sha256sum -c --strict";
        print "tar -xJf \"%{SOURCE" rust_source "}\"";
        print "cd ukectl";
        print "%cargo_prep";
        print ")";
        preps++;
        next;
    }
    /^grep -Fxq .*application_version=.*%\{uke_control_version\}.* %\{SOURCE11\}$/ {
        print "grep -Fxq \047inline constexpr const char* application_version=\"" parent_version "\";\047 %{SOURCE11}";
        version_source++;
        next;
    }
    /^install -m644 %\{SOURCE11\} "\$\{version_headers\[0\]\}"$/ {
        print "sed \047s/application_version=\"" version_pattern "\"/application_version=\"%{uke_control_version}\"/\047 %{SOURCE11} > \"${version_headers[0]}\"";
        print "grep -Fxq \047inline constexpr const char* application_version=\"%{uke_control_version}\";\047 \"${version_headers[0]}\"";
        generated_header++;
        next;
    }
    /^# UKE_UKECTL29_BUILD_BEGIN$/ {
        build = 1;
        builds++;
        next;
    }
    /^# UKE_UKECTL29_BUILD_END$/ {
        if (!build || compile_lines != 1 || legacy_tests != 1) invalid = 1;
        build = 0;
        print "# Build the public Rust command and startup helper, then run the capacity fixture.";
        print "(";
        print "cd %{_builddir}/ukectl";
        print "cargo build --offline --release --target-dir target";
        print ")";
        print "install -m755 %{_builddir}/ukectl/target/release/ukectl build/ukectl";
        print "CXX=\"$CXX\" bash tests/root-capacity.sh";
        next;
    }
    build {
        if (/ -o build\/ukectl src\/ukectl\.cpp /) compile_lines++;
        if (/^CXX="\$CXX" bash tests\/root-capacity\.sh$/) legacy_tests++;
        next;
    }
    /^ln -s uke-control %\{buildroot\}\/usr\/bin\/ukectl$/ {
        print "install -Dm755 %{_builddir}/ukectl/target/release/ukectl-cli %{buildroot}/usr/bin/ukectl";
        entries++;
        next;
    }
    /^test "\$\(readlink %\{buildroot\}\/usr\/bin\/ukectl\)" = uke-control$/ {
        print "test -x %{buildroot}/usr/bin/ukectl";
        print "test ! -L %{buildroot}/usr/bin/ukectl";
        entry_checks++;
        next;
    }
    /^bash %\{_builddir\}\/uke-control-ukectl29\/check\.sh %\{buildroot\}$/ {
        print "(";
        print "cd %{_builddir}/ukectl";
        print "cargo test --offline --target-dir target";
        print "bash tests/check-installed-startup.sh %{buildroot}";
        print "bash tests/check-installed-cli.sh %{buildroot} %{uke_control_version}";
        print ")";
        checks++;
        next;
    }
    /^%changelog$/ {
        print;
        print "* Sun Nov 29 2026 Uke Linux - 2.18.0-1";
        print "- Install the Rust ukectl command and startup helper.";
        print "";
        changelogs++;
        next;
    }
    { print; }
    END {
        if (versions != 1 || version_source != 1 || generated_header != 1 ||
            sources != 1 || preps != 1 || builds != 1 || entries != 1 ||
            entry_checks != 1 || checks != 1 ||
            changelogs != 1 || invalid || build || duplicate_source) {
            print "The packaging layout differs from reviewed Uke Unstable " parent_version > "/dev/stderr";
            exit 1;
        }
    }
' "$parent"
