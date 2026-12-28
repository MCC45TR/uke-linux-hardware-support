#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Summarize one bounded receipt on the host. For descriptive matched trials:
# bash report.sh before1 before2 before3 -- after1 after2 after3
# A meter receipt is one trial. Its three intervals are not independent runs.
set -euo pipefail
export LC_ALL=C
here=$(cd -- "$(dirname -- "$0")" && pwd)

reject() {
    printf '%s\n' "$1" >&2
    exit 2
}

summarize() {
    [[ -f $1 && -r $1 ]] || reject 'Missing receipt'
    # Keep malformed data (including jq parse errors) out of the report.
    if ! { head -c 262145 < "$1" | jq -Rse -f "$here/report.jq"; } 2>/dev/null; then
        reject 'Invalid, oversized or incomplete receipt'
    fi
}

if (( $# == 1 )); then
    summarize "$1"
else
    (( $# >= 7 && $# <= 61 && $# % 2 == 1 )) || reject 'Supply one receipt or 3 to 30 matched pairs'
    n=$(( ($#-1)/2 ))
    mid=$(( n+1 ))
    [[ ${!mid} == -- ]] || reject 'Separate equal groups of matched trials with --'
    # Complete all input validation before printing any comparison.
    reports=$(
        for file in "${@:1:n}" "${@:mid+1}"; do
            summarize "$file"
        done
    )
    printf '%s\n' "$reports" | jq -se --argjson n "$n" -f "$here/compare.jq"
fi
