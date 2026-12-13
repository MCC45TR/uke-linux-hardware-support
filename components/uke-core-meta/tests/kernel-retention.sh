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
echo 'Kernel retention guards passed'
