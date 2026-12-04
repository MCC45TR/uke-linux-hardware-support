#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail

scratch=$(mktemp -d)
trap 'find "$scratch" -depth -delete' EXIT
source "$1"
locate() { attributes=$scratch; }
active_swap() { [[ $active == true ]]; }
supported_kernel() { [[ $kernel == reviewed ]]; }
available_memory() { printf '%s\n' "$mem_available"; }
require_root() { :; }
lock_device() { :; }
invoke() ( main "$@" )

active=true
kernel=reviewed
mem_available=1048576
page=$(getconf PAGE_SIZE)
printf '%s\n' "$((65536 * page))" > "$scratch/disksize"
printf '%s\n' 'lzo [lzo-rle] lz4 lz4hc zstd deflate 842' > "$scratch/comp_algorithm"
printf '%s\n' '#1: lzo lzo-rle lz4 lz4hc [zstd] deflate 842' \
    '#3: lzo lzo-rle lz4 [lz4hc] zstd deflate 842' > "$scratch/recomp_algorithm"
printf '%s\n' '1048576 650123 671744 0 700000 0 40 96 100' > "$scratch/mm_stat"
printf '%s\n' 1 > "$scratch/initstate"
printf '%s\n' none > "$scratch/backing_dev"
touch "$scratch/recompress"
sha256sum "$scratch/"{disksize,comp_algorithm,recomp_algorithm,mm_stat,initstate,backing_dev} > "$scratch/expected.sha256"

invoke status zram0 | jq -e '
    .primary == "lzo-rle" and .scan_slots == 65536 and .memory.huge_pages == 96 and .profile_kernel_supported == true and
    .secondary == [{"priority":1,"algorithm":"zstd"},{"priority":3,"algorithm":"lz4hc"}]
' >/dev/null
invoke plan zram0 1 | jq -e '
    .operation == "plan" and .algorithm == "zstd" and .max_page_attempts == 128 and
    .before.compressed_bytes == 650123 and .after == null
' >/dev/null
[[ ! -s $scratch/recompress ]]

invoke run zram0 3 32 | jq -e '
    .operation == "completed" and .max_page_attempts == 32 and .algorithm == "lz4hc" and .before == .after
' >/dev/null
grep -Fx 'type=huge priority=3 algo=lz4hc max_pages=32' "$scratch/recompress" >/dev/null
before_large=$(< "$scratch/recompress")
invoke plan zram0 1 --min-size 2048 | jq -e '
    .profile == "large" and .operation == "plan" and .min_compressed_bytes == 2048 and
    .algorithm == "zstd" and .max_page_attempts == 128 and .after == null
' >/dev/null
[[ $(< "$scratch/recompress") == "$before_large" ]]
invoke run zram0 3 48 --min-size 1536 | jq -e '
    .profile == "large" and .operation == "completed" and .min_compressed_bytes == 1536 and
    .max_page_attempts == 48 and .algorithm == "lz4hc"
' >/dev/null
grep -Fx 'threshold=1536 priority=3 algo=lz4hc max_pages=48' "$scratch/recompress" >/dev/null
sha256sum --check --status "$scratch/expected.sha256"
saved=$(< "$scratch/recompress")
unchanged() { [[ $(< "$scratch/recompress") == "$saved" ]]; }
refuses() {
    if invoke "$@" >"$scratch/failure.log" 2>&1; then
        printf 'Unexpected success for %s\n' "$*" >&2
        exit 1
    fi
    unchanged
}

refuses run zram0 2
refuses run zram0 1 0
refuses run zram0 1 1025
refuses run zram0 1 01
refuses run zram0 1 ''
refuses run ../zram0 1
refuses run zram0 1 --min-size
refuses run zram0 1 --min-size 0
refuses run zram0 1 --min-size 01536
refuses run zram0 1 --min-size "$page"
refuses run zram0 1 --min-size 1536 --min-size 2048
printf '%s\n' '1048576 500 671744 0 700000 0 40 96 100' > "$scratch/mm_stat"
refuses run zram0 1 --min-size 1024
printf '%s\n' '1048576 650123 671744 0 700000 0 40 96 100' > "$scratch/mm_stat"
active=false
refuses run zram0 1
active=true
kernel=unreviewed
refuses run zram0 1
kernel=reviewed
mem_available=131072
refuses run zram0 1
mem_available=1048576
printf '%s\n' "$((2097153 * page))" > "$scratch/disksize"
refuses run zram0 1
printf '%s\n' "$((65536 * page))" > "$scratch/disksize"
printf '%s\n' '1048576 650123 671744 0 700000 0 40 65537 65537' > "$scratch/mm_stat"
refuses run zram0 1
printf '%s\n' '1048576 650123 671744 0 700000 0 40 96 100' > "$scratch/mm_stat"
printf '%s\n' /dev/sdz > "$scratch/backing_dev"
refuses run zram0 1
printf '%s\n' none > "$scratch/backing_dev"
printf '%s\n' 'unrecognized ABI' > "$scratch/recomp_algorithm"
refuses run zram0 1
unlink -- "$scratch/recomp_algorithm"
invoke status zram0 | jq -e '.recompression_available == false and .secondary == []' >/dev/null
refuses run zram0 1
printf '%s\n' 'Zram recompression status, bounded request and refusal fixtures passed.'
