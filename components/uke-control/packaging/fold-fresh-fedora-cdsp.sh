#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail

if [[ $# != 4 || ! -d $1 || ! -d $2 || ! -d $3 || ! $4 =~ ^[0-9a-f]{64}$ ]]; then
    printf 'Usage: %s SIGNED_PARENT_SOURCE OUTPUT_SOURCES OUTPUT_SPECS PARENT_SPEC_SHA256\n' "$0" >&2
    exit 64
fi

parent=$(realpath -- "$1")
sources=$(realpath -- "$2")
specs=$(realpath -- "$3")
owner=$(cd -- "$(dirname -- "$0")" && pwd -P)
archive=uke-managed-firmware-normal735-runtime.tar.xz
patch=managed-firmware-current-73635.patch
printf '%s  %s\n' "$4" "$parent/uke-control.spec" | sha256sum --strict --quiet -c -

stage=$(mktemp -d)
trap 'rm -r -- "$stage"' EXIT
tar -xJf "$parent/$archive" -C "$stage"
(
    cd "$stage"
    sha256sum --check --strict --quiet SHA256SUMS
    install -m644 "$owner/$patch" "$patch"
    awk -v patch="$patch" '
        /^patch --batch --fuzz=0 -p1 < .*managed-firmware-normal-abi\.patch"$/ {
            print;
            print "patch --batch --fuzz=0 -p1 < \"$inputs/" patch "\"";
            applies++;
            next;
        }
        /^patch --batch --fuzz=0 -Rp1 < .*managed-firmware-normal-abi\.patch"$/ {
            print "patch --batch --fuzz=0 -Rp1 < \"$inputs/" patch "\"";
            reversals++;
        }
        { print; }
        END { if (applies != 1 || reversals != 1) exit 1; }
    ' check.sh > check.new
    mv -- check.new check.sh
    sha256sum managed-firmware-normal-abi.patch uke-cdsp-pogo-firmware-0.2-14.fc46.src.rpm \
        parent-key.gpg check.sh "$patch" > SHA256SUMS
    tar --format=gnu --sort=name --owner=0 --group=0 --numeric-owner --mtime='2026-11-29 00:00Z' \
        -cJf "$sources/$archive" SHA256SUMS check.sh managed-firmware-normal-abi.patch \
        "$patch" parent-key.gpg uke-cdsp-pogo-firmware-0.2-14.fc46.src.rpm
)
digest=$(sha256sum "$sources/$archive")

find "$parent" -maxdepth 1 -type f ! -name uke-control.spec ! -name "$archive" \
    -exec cp --reflink=auto -t "$sources" -- {} +
awk -v digest="${digest%% *}" '
    $0 == "%global uke_control_version 2.17.6" {
        print "%global uke_control_version 2.17.8";
        version++;
        next;
    }
    $1 == "printf" && $5 == "%{SOURCE102}" && $6 == "|" {
        sub($4, digest);
        archive++;
    }
    /^grep -Fxq .*application_version=.*%\{uke_control_version\}.* %\{SOURCE11\}$/ {
        print "grep -Fxq \047inline constexpr const char* application_version=\"2.17.6\";\047 %{SOURCE11}";
        version_source++;
        next;
    }
    /^install -m644 %\{SOURCE11\} "\$\{version_headers\[0\]\}"$/ {
        print "sed \047s/application_version=\"2[.]17[.]6\"/application_version=\"%{uke_control_version}\"/\047 %{SOURCE11} > \"${version_headers[0]}\"";
        print "grep -Fxq \047inline constexpr const char* application_version=\"%{uke_control_version}\";\047 \"${version_headers[0]}\"";
        version_header++;
        next;
    }
    /^%changelog$/ {
        print;
        print "* Sun Nov 29 2026 Uke Linux - 2.17.8-1";
        print "- Admit verified idle CDSP firmware preparation on the signed 7.3.6-35 Fedora recovery kernel.";
        print "";
        changelog++;
        next;
    }
    { print; }
    END { if (version != 1 || archive != 1 || version_source != 1 || version_header != 1 || changelog != 1) exit 1; }
' "$parent/uke-control.spec" > "$specs/uke-control.spec"
