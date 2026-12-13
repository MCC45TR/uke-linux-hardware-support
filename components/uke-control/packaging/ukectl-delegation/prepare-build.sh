#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail

if [[ $# != 1 ]]; then
    printf 'Usage: %s UKE_CONTROL_SOURCE_ROOT\n' "$0" >&2
    exit 64
fi

overlay=$(dirname -- "$(realpath -e -- "$0")")
cd -- "$(realpath -e -- "$1")"
staged_source=build/ukectl-delegation-src
mkdir -p "$staged_source/src"
bash "$overlay/apply.sh" . "$staged_source"

# Reuse the reviewed build and link flags of the legacy executable. Keep that
# executable available for the differential checks in the same package build.
awk -v directory="$staged_source/src" '
    /^build\/uke-control: src\/main\.cpp / {
        sub(/^build\/uke-control:/, "build/uke-control-delegated:");
        sub(/src\/main\.cpp/, directory "/main.cpp");
        print $0 " " directory "/ukectl-delegation.hpp src/version.hpp";
        rule = 1;
        next;
    }
    rule {
        if ($0 !~ /^\t.* -o \$@ src\/main\.cpp /) {
            invalid = 1;
            exit 1;
        }
        sub(/src\/main\.cpp/, directory "/main.cpp");
        print;
        rule = 0;
        recipes++;
    }
    END { if (rule || invalid || recipes != 1) exit 1; }
' Makefile > build/ukectl-delegation.mk
