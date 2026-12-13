#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Source-only overlay for the retained Control 2.17.0-64 release.
set -euo pipefail
parent=$(realpath -- "${1:?Pass the verified Control SRPM source directory}")
color=$(realpath -- "${2:?Pass the verified O82 0.8.0-2 source directory}")
output=$(realpath -m -- "${3:?Pass a new source output directory}")
test ! -e "$output"
test "$(rpmspec --target aarch64 -q --srpm --qf '%{NAME}-%{VERSION}-%{RELEASE}' \
    "$parent/uke-control.spec")" = uke-control-2.17.0-64.fc46
test "$(rpmspec --target aarch64 -q --srpm --qf '%{NAME}-%{VERSION}-%{RELEASE}' \
    "$color/uke-o82-color-profile.spec")" = uke-o82-color-profile-0.8.0-2.fc46
tar -xOJf "$parent/retained-o82-color-0.7.0.tar.xz" ./o82-color-profile.cpp |
    sha256sum | grep -Fx '89c8aae6054e016724ddf49b251a259298003286e2cc12a946f4e6fc30ad7392  -'
test "$(grep -Fc 'Release: 64%{?dist}' "$parent/uke-control.spec")" = 2
test "$(grep -c '^Source126:' "$parent/uke-control.spec")" = 1
! grep -q '^Source127:' "$parent/uke-control.spec"
test "$(grep -c '^tar -xJf %{SOURCE19} -C ' "$parent/uke-control.spec")" = 1
test "$(grep -Fc 'cp %{_builddir}/uke-control-2.8.1/o82-source/o82-color-profile.cpp .' \
    "$parent/uke-control.spec")" = 1

mkdir -p -- "$output"
cp -t "$output" -- "$parent/"*
tar --sort=name --mtime='@1795305600' --owner=0 --group=0 --numeric-owner -cJf \
    "$output/uke-o82-factory-preview-sources.tar.xz" -C "$color" \
    o82-color-profile.cpp o82-factory-lut.hpp o82-factory-persist.hpp O82-COLOR-PROFILE.md
sed -e 's/^Release: 64%/Release: 65%/' \
    -e '/^Source126:/a Source127: uke-o82-factory-preview-sources.tar.xz' \
    -e "/^tar -xJf %{SOURCE19} -C /a tar -xJf %{SOURCE127} -C '%{_builddir}/uke-control-2.8.1/o82-source/'" \
    -e '/^cp %{_builddir}.*o82-source\/o82-color-profile.cpp \.$/a cp %{_builddir}/uke-control-2.8.1/o82-source/o82-factory-lut.hpp %{_builddir}/uke-control-2.8.1/o82-source/o82-factory-persist.hpp .' \
    -e '/^%changelog/a * Sun Nov 22 2026 Uke contributors - 2.17.0-65\n- Validate fitted O82 persist tables and generate opt-in private D65 ICC previews.\n' \
    "$parent/uke-control.spec" > "$output/uke-control.spec"
test "$(rpmspec --target aarch64 -q --srpm --qf '%{NAME}-%{VERSION}-%{RELEASE}' \
    "$output/uke-control.spec")" = uke-control-2.17.0-65.fc46
