#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail
source "$1"
running=7.3.8-36-unstable
status='{"complete":true,"issues":[],"running_kernel":"7.3.8-36-unstable",
 "pending_slot_switch":false,"current_slot":"b","next_boot_slot":"b","gpt_selected_slot":"b",
 "kernel_approval":{"state":"accepted","phase":"stable","running_kernel_approved":true,
 "accepted_kernel_verified":true,"candidate_kernel":null,"accepted_kernel":"7.3.8-36-unstable","accepted_slot":"b"},
 "slots":[{"slot":"a","kernel_release":"7.3.8-35-unstable","bootable":true,"boot_successful":true,
 "kernel_source":"boot_image_linux_banner"},{"slot":"b","kernel_release":"7.3.8-36-unstable",
 "bootable":true,"boot_successful":true,"kernel_source":"boot_image_linux_banner"}]}'
accepted "$running" <<<"$status"
for change in '.complete=false' '.pending_slot_switch=true' '.slots[0].bootable=false'     '.slots[1].boot_successful=false' '.next_boot_slot="a"' '.gpt_selected_slot="a"'     '.kernel_approval.phase="trial"' '.kernel_approval.candidate_kernel="7.3.8-37-unstable"'     '.kernel_approval.accepted_kernel_verified=false' '.slots[0].slot="b"' '.issues=["pending"]'; do
    if jq "$change" <<<"$status" | accepted "$running"; then exit 1; fi
done
extent=$'Name: fedora_esp\nExtents:\n0 .. 1048575 linear super 2048\n----'
[[ $(esp_sector <<<"$extent") == 2048 ]]
for bad in "${extent/super/unrelated}" "${extent/2048/-1}" "${extent/esp/boot}" "$extent"$'\n'"$extent"; do
    if esp_sector <<<"$bad"; then exit 1; fi
done
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
printf '%s\n' old old-core >"$tmp/wanted"
plan='{"version":"1.0","rpms":[{"action":"Remove","repo_id":"@System","nevra":"old-core"},
{"action":"Remove","repo_id":"@System","nevra":"old"}]}'
exact_plan "$tmp/wanted" <(echo "$plan")
for change in '.rpms[0].action="Install"' '.rpms[1].nevra="other"' '.rpms+=.rpms'     '.rpms=[]' '.groups=[]' '.rpms[0].repo_id="remote"'; do
    if exact_plan "$tmp/wanted" <(jq "$change" <<<"$plan"); then exit 1; fi
done
work=$tmp
# DNF writes its transaction table to stdout and progress to stderr.
# Retain unknown output, partial steps and errors from either stream.
(
    work=$tmp/logs
    mkdir "$work"
    row=' senemos-uke-linux-kernel-mainline-dev-core aarch64 0:7.4.0-24.fc46 @commandline 500.0 MiB'
    step='[  2/118] Removing senemos-uke-linux-ke 100% | 125.0   B/s |   3.0   B |  00m00s'
    echo senemos-uke-linux-kernel-mainline-dev-core-7.4.0-24.fc46.aarch64 >"$work/wanted"
    dnf=(mock_dnf --cacheonly)
    mock_dnf() {
        [[ "$*" == '--cacheonly replay plan' ]] || return 11
        printf '%s\n' "$row" "${row/@commandline/<unknown>}" "${row/24.fc/25.fc}" "$row unexpected" 'warning: disk space'
        printf '%s\n' "$step" "${step/100%/50%}" "$step warning" 'error: test' >&2
        return "$status_code"
    }
    printf '%s\n' "${row/24.fc/25.fc}" "$row unexpected" 'warning: disk space' \
        "${step/100%/50%}" "$step warning" 'error: test' \
        'DNF kernel cleanup: planned package rows=2 completed removal steps=1' >"$tmp/want-log"
    for status_code in 0 23; do
        rc=0
        retention_dnf replay plan >"$tmp/got-log" 2>&1 || rc=$?
        [[ $rc == "$status_code" ]]
        [[ $(<"$tmp/want-log") == "$(<"$tmp/got-log")" ]]
    done
)
# A single query checks the full protected cohort. On error, retry
# visibly for diagnostics, but never turn a failed check into success.
(
    family=senemos-uke-linux-kernel-mainline-dev
    declare -A keep=([running]=1) core_pkg=([running]=7.4.0-17.fc46)
    rpm() {
        [[ $1 == -q ]] || return 14
        shift
        if [[ $1 == --quiet ]]; then
            shift
        else
            echo 'show missing packages'
        fi
        [[ $* == "$family-7.4.0-17.fc46.aarch64 $family-core-7.4.0-17.fc46.aarch64 $family-deploy-control-7.4.0-17.fc46.noarch" ]] || return 13
        return "$rpm_status"
    }
    rpm_status=0
    [[ $(verify_protected) == "Verified 3 protected packages after removal" ]]
    rpm_status=1
    if (verify_protected) >"$tmp/rpm-check" 2>&1; then exit 1; fi
    grep -Fxq 'show missing packages' "$tmp/rpm-check"
    grep -Fq 'missing protected package after replay' "$tmp/rpm-check"
)
declare -A main_pkg=() core_pkg=() keep=()
for version in 7.3.6-35 7.3.7-41 7.3.8-9 7.3.8-35 7.3.8-36 7.3.8-37; do
    main_pkg[$version-unstable]=$version.fc46
    core_pkg[$version-unstable]=$version.fc46
done
keep[7.3.8-35-unstable]=1
keep[$running]=1
keep[7.3.6-35-unstable]=1
remove=()
select_pairs
expected=("$family"{,-core}-7.3.7-41.fc46.aarch64 "$family"{,-core}-7.3.8-9.fc46.aarch64)
[[ ${remove[*]} == "${expected[*]}" ]]
unset 'core_pkg[7.3.8-37-unstable]'
if select_pairs; then exit 1; fi
family=senemos-uke-linux-kernel-mainline-dev
[[ $(dev_release 7.4.0-15) == 7.4.0-15-unstable ]]
[[ $(dev_release 7.4.0-16) == 7.4.0-16-senemos-development ]]
[[ $(dev_release 7.3.9-71) == 7.3.9-71-unstable ]]
for bad in 7.4.0-016 7.4.0-0 7.4.0-16.fc46 7.4.1-1; do
    if dev_release "$bad"; then exit 1; fi
done
main_pkg=() core_pkg=() keep=() remove=()
declare -A companion=()
running=$(dev_release 7.4.0-42)
# Nine installed cohorts, two current slots and four historical receipts.
(
    dir=$tmp/standalone
    mkdir -m700 "$dir"
    state=$(jq '.slots[0].kernel_release="7.4.0-40-senemos-development" |
                .slots[1].kernel_release="7.4.0-42-senemos-development"' <<<"$status")
    answer=matched
    uke-recoveryctl() { printf 'mode=standalone\nversion=3.22.2\nsystem_slot=2\nboot_pair=%s\n' "$answer"; }
    keep=() remove=() main_pkg=() core_pkg=() companion=()
    for version in 7.3.9-71 7.4.0-{6,7,8,9,15,39,40,42}; do
        abi=$(dev_release "$version")
        main_pkg[$abi]=$version.fc46
        core_pkg[$abi]=$version.fc46
        companion[$abi]=$version.fc46
    done
    for n in 6 7 8 9; do
        slot=b
        if [[ $n == 9 ]]; then slot=a; fi
        abi=7.4.0-$n-unstable
        receipt=$dir/pair.$slot.$abi
        printf '%s %s %064d %064d %064d\n' "$slot" "$abi" 1 2 3 >"$receipt"
    done
    recovery_pins "$dir" "$status"
    [[ ${#keep[@]} == 4 ]]
    keep=()
    recovery_pins "$dir" "$state"
    [[ ${#keep[@]} == 0 ]]
    select_pairs
    [[ ${#remove[@]} == 12 && ${#keep[@]} == 5 ]]
    for n in 6 7 8 9; do
        [[ " ${remove[*]} " == *" $family-7.4.0-$n.fc46.aarch64 "* ]]
    done
    (
        exec 7<"$dir"
        flock -xn 7
        if recovery_pins "$dir" "$state" lock; then exit 1; fi
    )
    answer=unverified
    if recovery_pins "$dir" "$state"; then exit 1; fi
    answer=matched
    if recovery_pins "$dir" "$(jq '.current_slot="a"' <<<"$state")"; then exit 1; fi
    touch "$dir/firmware-request"
    if recovery_pins "$dir" "$state"; then exit 1; fi
    rm "$dir/firmware-request"
    ln -s /nonexistent "$dir/pair.b.7.4.0-11-unstable"
    if recovery_pins "$dir" "$state"; then exit 1; fi
    rm "$dir/pair.b.7.4.0-11-unstable"
    chmod 644 "$receipt"
    if recovery_pins "$dir" "$state"; then exit 1; fi
    chmod 600 "$receipt"
    sed -i 's/^a /b /' "$receipt"
    if recovery_pins "$dir" "$state"; then exit 1; fi
    echo 'invalid' >"$receipt"
    if recovery_pins "$dir" "$state"; then exit 1; fi
    echo 'Four superseded sets, five retained, Recovery refusal paths passed'
)
for version in 7.3.9-{68,71} 7.4.0-{6,9,15,16,20,38,39,40,42,43}; do
    abi=$(dev_release "$version")
    main_pkg[$abi]=$version.fc46
    core_pkg[$abi]=$version.fc46
    companion[$abi]=$version.fc46
done
keep[7.4.0-6-unstable]=1
keep[7.4.0-20-senemos-development]=1
select_pairs
expected=()
for version in 7.3.9-68 7.4.0-{9,16,38}; do
    expected+=("$family"{,-core}-$version.fc46.aarch64 "$family-deploy-control-$version.fc46.noarch")
done
[[ ${remove[*]} == "${expected[*]}" ]]
keep[7.4.0-1-unstable]=1
if select_pairs; then exit 1; fi
unset 'keep[7.4.0-1-unstable]'
companion[$running]=7.4.0-41.fc46
if select_pairs; then exit 1; fi
unset 'companion[$running]'
if select_pairs; then exit 1; fi
if exact_plan "$tmp/wanted" <(jq '.version="2.0"' <<<"$plan"); then exit 1; fi

# Original no-ESP fastboot seed as emitted by the image builder.
lpdump() {
    echo "Slot ${1#*=}:"
    cat <<'TABLE'
Metadata version: 10.0
Metadata size: 440 bytes
Metadata max size: 65536 bytes
Metadata slot count: 3
Header flags: none
Partition table:
------------------------
  Name: system_b
  Group: uke_seed
  Attributes: none
  Extents:
    0 .. 1677311 linear super 2048
------------------------
  Name: system_a
  Group: uke_seed
  Attributes: none
  Extents:
    0 .. 6709247 linear super 1679360
------------------------
Super partition layout:
------------------------
super: 2048 .. 1679360: system_b (1677312 sectors)
super: 1679360 .. 8388608: system_a (6709248 sectors)
------------------------
Block device table:
------------------------
  Partition name: super
  First sector: 2048
  Size: 4294967296 bytes
  Flags: none
------------------------
Group table:
------------------------
  Name: default
  Maximum size: 0 bytes
  Flags: none
------------------------
  Name: uke_seed
  Maximum size: 4293918720 bytes
  Flags: none
------------------------
TABLE
    if [[ $1 == "--slot=$changed" ]]; then echo '  Name: esp'; fi
}
blkid() {
    case "$3:$5" in
        1048576:LABEL) echo FEDORA_RESCUE ;;
        1048576:TYPE) echo ext4 ;;
        859832320:LABEL) echo linux_swap ;;
        859832320:TYPE) echo "$swap_type" ;;
        *) return 1 ;;
    esac
}
changed=none swap_type=swap
[[ $(efi_release) == no-esp ]]
for changed in 0 1 2; do
    if efi_release; then exit 1; fi
done
changed=none swap_type=vfat
if efi_release; then exit 1; fi
echo 'Kernel retention guards passed'
