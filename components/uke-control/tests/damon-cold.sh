#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail

scratch=$(mktemp -d)
trap 'find "$scratch" -depth -delete' EXIT
source "$1"
damon=$scratch/kdamonds
instance=$damon/0
file=$scratch/backing
mkdir -p "$damon"
touch "$file"
page=$(getconf PAGE_SIZE)
end=$(( page * 1000 ))
mapping="$(( end - 4 * page )) $end"
mode=normal
require_root() { :; }
check_interface() { :; }
lock_damon() { :; }
target_start() { printf '%s\n' 654; }
target_range() { printf '%s\n' "$mapping"; }
sleep() {
    if [[ $mode == changes ]]; then mapping="$page $(( page * 8 ))"; fi
}
write_value() {
    local value=$1 attr=$2
    printf '%s %s\n' "${attr#"$damon/"}" "$value" >> "$scratch/writes"
    case "${attr#"$damon/"}" in
        nr_kdamonds)
            if [[ $value == 1 ]]; then
                mkdir -p "$instance"
                printf '%s\n' off > "$instance/state"
                printf '%s\n' 888 > "$instance/pid"
            elif [[ -d $instance ]]; then
                find "$instance" -depth -delete
            fi
            ;;
        0/state)
            if [[ $value == update_schemes_stats ]]; then
                local stats=$instance/contexts/0/schemes/0/stats
                printf '%s\n' 1234 > "$stats/sz_tried"
                printf '%s\n' 1234 > "$stats/sz_applied"
                printf '%s\n' 2 > "$stats/nr_snapshots"
                return
            fi
            ;;
        0/contexts/0/schemes/0/quotas/ms)
            if [[ $mode == quota_error ]]; then return 1; fi
            ;;
    esac
    mkdir -p -- "${attr%/*}"
    printf '%s\n' "$value" > "$attr"
}

run() ( main "$@" )
refuses() {
    if run "$@" >"$scratch/result" 2>"$scratch/stderr"; then
        printf 'Unexpected success in %s mode\n' "$mode" >&2
        exit 1
    fi
}

printf '%s\n' 1 > "$damon/nr_kdamonds"
refuses 77 "$file"
[[ ! -e $scratch/writes && $(< "$damon/nr_kdamonds") == 1 ]]

printf '%s\n' 0 > "$damon/nr_kdamonds"
run 77 "$file" | jq -e --argjson bytes "$(( 4 * page ))" '
    .pid == 77 and .mapping_bytes == $bytes and .attempted_bytes == 1234 and
    .advised_bytes == 1234 and .snapshots == 2
' >/dev/null
grep -Fx '0/contexts/0/schemes/0/action cold' "$scratch/writes" >/dev/null
grep -Fx '0/contexts/0/schemes/0/quotas/bytes 524288' "$scratch/writes" >/dev/null
grep -Fx '0/contexts/0/schemes/0/stats/max_nr_snapshots 16' "$scratch/writes" >/dev/null
[[ ! -e $instance && $(< "$damon/nr_kdamonds") == 0 ]]

mode=quota_error
: > "$scratch/writes"
refuses 77 "$file"
if grep -Fx '0/state on' "$scratch/writes"; then exit 1; fi
[[ ! -e $instance && $(< "$damon/nr_kdamonds") == 0 ]]

mode=changes
: > "$scratch/writes"
refuses 77 "$file"
grep -Fx '0/state on' "$scratch/writes" >/dev/null
grep -Fx '0/state off' "$scratch/writes" >/dev/null
[[ ! -e $instance && $(< "$damon/nr_kdamonds") == 0 ]]

printf '%s\n' 'DAMON cold selection, quota refusal, existing-owner refusal and cleanup passed.'
