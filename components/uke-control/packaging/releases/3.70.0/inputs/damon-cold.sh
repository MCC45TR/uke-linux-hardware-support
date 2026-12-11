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
mapping="$(( end - 4 * page )) $end 00000000"
mode=normal
require_root() { :; }
check_interface() { :; }
lock_damon() { :; }
target_start() { printf '%s\n' 654; }
target_range() { printf '%s\n' "$mapping"; }
sleep() {
    printf '%s\n' "$1" >> "$scratch/waits"
    case "$mode" in
        changes) mapping="$page $(( page * 8 )) 00000000" ;;
        offset_changes) mapping="${mapping% *} 00001000" ;;
        second_mapping_changes) printf '%s\n' "$second_moved_maps" > "$scratch/maps" ;;
    esac
    return 0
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
grep -Fx '0/contexts/0/schemes/0/watermarks/metric none' "$scratch/writes" >/dev/null
grep -Fx '0/contexts/0/schemes/0/stats/max_nr_snapshots 16' "$scratch/writes" >/dev/null
[[ ! -e $instance && $(< "$damon/nr_kdamonds") == 0 ]]

: > "$scratch/writes"
: > "$scratch/waits"
budget_kib=$((page / 1024))
run 77 "$file" --idle-ms 4500 --budget-kib "$budget_kib" | jq -e --argjson page "$page" '
    .minimum_idle_ms == 4500 and .budget_bytes_per_second == $page and .observation_seconds == 7 and
    .advised_bytes == 1234
' >/dev/null
grep -Fx '0/contexts/0/schemes/0/access_pattern/age/min 45' "$scratch/writes" >/dev/null
grep -Fx "0/contexts/0/schemes/0/quotas/bytes $page" "$scratch/writes" >/dev/null
[[ $(wc -l < "$scratch/waits") == 14 ]]
[[ ! -e $instance && $(< "$damon/nr_kdamonds") == 0 ]]

: > "$scratch/writes"
run 77 "$file" --free-watermarks 1000,400,0 --budget-kib "$budget_kib" | jq -e '
    .watermarks == {metric:"free_mem_rate",high:1000,mid:400,low:0,interval_us:1000000}
' >/dev/null
for entry in 'high 1000' 'mid 400' 'low 0' 'interval_us 1000000' 'metric free_mem_rate'; do
    grep -Fx "0/contexts/0/schemes/0/watermarks/$entry" "$scratch/writes" >/dev/null
done
[[ ! -e $instance && $(< "$damon/nr_kdamonds") == 0 ]]

: > "$scratch/writes"
refuses 77 "$file" --idle-ms
refuses 77 "$file" --idle-ms 350
refuses 77 "$file" --idle-ms 10100
refuses 77 "$file" --idle-ms 500 --idle-ms 600
refuses 77 "$file" --budget-kib 0
refuses 77 "$file" --budget-kib 513
refuses 77 "$file" --budget-kib "$((budget_kib + 1))"
refuses 77 "$file" --budget-kib 128 --budget-kib 64
refuses 77 "$file" --free-watermarks
refuses 77 "$file" --free-watermarks 700,400
refuses 77 "$file" --free-watermarks 700,400,100,0
refuses 77 "$file" --free-watermarks 0700,400,100
refuses 77 "$file" --free-watermarks 1001,400,100
refuses 77 "$file" --free-watermarks 700,700,100
refuses 77 "$file" --free-watermarks 700,100,400
refuses 77 "$file" --free-watermarks 700,400,100 --free-watermarks 600,300,0
[[ ! -s $scratch/writes ]]

mode=quota_error
: > "$scratch/writes"
refuses 77 "$file"
if grep -Fx '0/state on' "$scratch/writes"; then exit 1; fi
[[ ! -e $instance && $(< "$damon/nr_kdamonds") == 0 ]]

for mode in changes offset_changes; do
    : > "$scratch/writes"
    refuses 77 "$file"
    grep -Fx '0/state on' "$scratch/writes" >/dev/null
    grep -Fx '0/state off' "$scratch/writes" >/dev/null
    [[ ! -e $instance && $(< "$damon/nr_kdamonds") == 0 ]]
done

target_range() { scan_target_ranges "$scratch/maps"; }
mapping_line() {
    local path=$1 first=$2 last=$3 permissions=${4:-r--p} major minor inode
    read -r major minor inode < <(stat -Lc '%Hd %Ld %i' -- "$path")
    printf '%x-%x %s 00000000 %x:%x %s %s\n' "$first" "$last" "$permissions" "$major" "$minor" "$inode" "$path"
}
second="$scratch/second mapping"
guard="$scratch/unselected mapping"
touch "$second" "$guard"
single=$(mapping_line "$file" "$((8 * page))" "$((12 * page))")
excluded=$(mapping_line "$guard" "$((12 * page))" "$((16 * page))")
additional=$(mapping_line "$second" "$((16 * page))" "$((22 * page))")
second_moved_maps=$(printf '%s\n' "$single" "$excluded"; mapping_line "$second" "$((17 * page))" "$((23 * page))")
printf '%s\n' "$single" "$excluded" "$additional" > "$scratch/maps"

mode=normal
: > "$scratch/writes"
run 77 "$second" --also "$file" --budget-kib "$budget_kib" | jq -e --argjson page "$page" '
    .schema == "org.uke.control.damon-cold.v1" and .mapping_count == 2 and
    .mapping_bytes == 10*$page and .budget_bytes_per_second == $page
' >/dev/null
for region in "0/start $((8 * page))" "0/end $((12 * page))" "1/start $((16 * page))" "1/end $((22 * page))"; do
    grep -Fx "0/contexts/0/targets/0/regions/$region" "$scratch/writes" >/dev/null
done
grep -Fx '0/contexts/0/targets/0/regions/nr_regions 2' "$scratch/writes" >/dev/null
grep -Fx '0/contexts/0/schemes/nr_schemes 1' "$scratch/writes" >/dev/null
[[ ! -e $instance && $(< "$damon/nr_kdamonds") == 0 ]]

: > "$scratch/writes"
ln -s "$second" "$scratch/second alias"
refuses 77 "$second" --also
refuses 77 "$second" --also "$scratch/second alias"
refuses 77 "$second" --also "$file" --also "$guard" --also "$file" --also "$guard"
refuses 77 "$second" --also "$scratch/absent"
printf '%s\n' "$single" "$excluded" > "$scratch/maps"
refuses 77 "$file" --also "$second"
{
    printf '%s\n' "$single" "$excluded"
    mapping_line "$second" "$((16 * page))" "$((22 * page))" rw-p
} > "$scratch/maps"
refuses 77 "$file" --also "$second"
{
    printf '%s\n' "$single" "$excluded" "$additional"
    mapping_line "$second" "$((25 * page))" "$((29 * page))"
} > "$scratch/maps"
refuses 77 "$file" --also "$second"
{
    printf '%s\n' "$single" "$excluded"
    mapping_line "$second" "$((16 * page))" "$((16 * page + 8388608))"
} > "$scratch/maps"
refuses 77 "$file" --also "$second"
[[ ! -s $scratch/writes ]]

mode=second_mapping_changes
printf '%s\n' "$single" "$excluded" "$additional" > "$scratch/maps"
refuses 77 "$file" --also "$second"
grep -Fx '0/state on' "$scratch/writes" >/dev/null
grep -Fx '0/state off' "$scratch/writes" >/dev/null
[[ ! -e $instance && $(< "$damon/nr_kdamonds") == 0 ]]

printf '%s\n' 'DAMON cold selection, shared multi-mapping quota, guarded mapping identity, watermarks and cleanup passed.'
