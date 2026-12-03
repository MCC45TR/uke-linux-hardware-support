#!/usr/bin/bash
# SPDX-License-Identifier: MIT
# Check the systemd and kernel contract on a disposable file on the selected disk.
set -euo pipefail

if (($# != 2)) || ((EUID == 0)); then
    printf 'Usage: bash %s WHOLE_BLOCK_DEVICE SCRATCH_DIRECTORY\n' "$0" >&2
    exit 64
fi

device=$(realpath -e -- "$1")
scratch=$(realpath -e -- "$2")
number=$(lsblk --raw -dn -o MAJ:MIN -- "$device")
[[ -b $device && -d $scratch && $number =~ ^[0-9]+:[0-9]+$ ]]
sysfs=$(realpath -e -- "/sys/dev/block/$number")
[[ $sysfs == /sys/devices/* && $sysfs != /sys/devices/virtual/* && ! -e $sysfs/partition ]]
[[ $(cat "$sysfs/diskseq") =~ ^[1-9][0-9]*$ ]]

backing=$(findmnt -n -o SOURCE -T "$scratch")
backing=${backing%%\[*}
if ! lsblk --raw -sn -o MAJ:MIN -- "$backing" | grep -Fx -- "$number" >/dev/null; then
    printf 'The scratch directory must be backed by the selected block device\n' >&2
    exit 1
fi

source=$(dirname -- "$0")/../src/io_budget.rs
mapfile -t settings < <(sed -nE 's/^    \("([a-z]+)", "([A-Za-z]+)", "([0-9]+)"\),$/\1 \2 \3/p' "$source")
test "${#settings[@]}" = 4
properties=()
tokens=()
for setting in "${settings[@]}"; do
    read -r key property value <<< "$setting"
    properties+=("--property=$property=/dev/block/$number $value")
    tokens+=("$key=$value")
done

file=$(mktemp -- "$scratch/uke-io-budget-device.XXXXXXXX")
trap 'unlink -- "$file"' EXIT
dd if=/dev/urandom of="$file" bs=1M count=8 oflag=direct status=none
timeout -k 2s 15s systemd-run --user --scope --quiet --collect --no-ask-password \
    --expand-environment=no --slice=app.slice "${properties[@]}" -- /usr/bin/bash -c '
        set -euo pipefail
        file=$1 number=$2 literal=$3
        shift 3
        test "$literal" = '\''${ARGUMENT WITH SPACES}'\''
        group=$(sed -n "s/^0:://p" /proc/self/cgroup)
        line=$(awk -v device="$number" '\''$1 == device {print}'\'' "/sys/fs/cgroup$group/io.max")
        for token; do [[ " $line " == *" $token "* ]]; done
        printf "%s\n" "$line"
        time -p dd if="$file" of=/dev/null bs=4096 count=2048 iflag=direct status=none
        awk -v device="$number" '\''
            $1 == device {
                print
                for (i=2; i<=NF; i++) if ($i ~ /^rbytes=/) {split($i, value, "="); bytes=value[2]}
            }
            END {exit !(bytes >= 8388608)}
        '\'' "/sys/fs/cgroup$group/io.stat"
    ' _ "$file" "$number" '${ARGUMENT WITH SPACES}' "${tokens[@]}"
