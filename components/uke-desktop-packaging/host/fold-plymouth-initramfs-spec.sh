#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail
export LC_ALL=C

if [[ $# -ne 4 ]]; then
    printf 'Usage: %s INPUT_KERNEL_SPEC VERIFIED_CORE_META_RPM EXPECTED_RPM_SHA256 OUTPUT_DIRECTORY\n' "$0" >&2
    exit 64
fi
spec=$(realpath -e -- "$1")
rpm_path=$(realpath -e -- "$2")
digest=$3
output=$(realpath -m -- "$4")
[[ ! -e $output && $digest =~ ^[0-9a-f]{64}$ ]]
[[ $(rpm -qp --qf '%{NAME}/%{ARCH}' "$rpm_path") == uke-core-meta/aarch64 ]]
rpm -qp --provides "$rpm_path" | grep -F 'uke-plymonth = 1.2.0-1.'
printf '%s  %s\n' "$digest" "$rpm_path" | sha256sum --check --strict
script=$(realpath -e -- "$(dirname -- "$0")/plymouth-initramfs-theme.sh")
read -r script_hash _ < <(sha256sum "$script")
rpm_name=${rpm_path##*/}
source_id=$(awk '/^Source[0-9]+:/ {
    field=$1; sub(/^Source/, "", field); sub(/:$/, "", field)
    if (field + 0 > max) max=field + 0
} END { if (max > 0) print max + 1; else exit 1 }' "$spec")

workspace=$(mktemp -d -- "$(dirname -- "$output")/.plymouth-spec.XXXXXXXX")
trap 'if [[ -d $workspace ]]; then find "$workspace" -depth -delete; fi' EXIT
awk -v number="$source_id" -v rpm_name="$rpm_name" -v digest="$digest" -v script_hash="$script_hash" '
    /^# UKE_EARLY_PLYMOUTH734_HEADER_END$/ {
        print "Source" number ": " rpm_name
        print "Source" (number + 1) ": plymouth-initramfs-theme.sh"
        header++
    }
    /^test -h %{uke_boot_userspace}\/base\/usr\/lib\/systemd\/system\/emergency\.service\.wants\/uke-emergency-adsp\.service$/ {
        rpm = "%{SOURCE" number "}"
        script = "%{SOURCE" (number + 1) "}"
        print "echo " digest " " rpm " | sha256sum -c --strict"
        print "echo " script_hash " " script " | sha256sum -c --strict"
        print "bash " script " build " rpm " %{uke_boot_userspace}"
        stage++
    }
    { print }
    END { if (header != 1 || stage != 1) exit 1 }
' "$spec" > "$workspace/${spec##*/}"
install -m644 -- "$script" "$workspace/"
install -m644 -- "$rpm_path" "$workspace/"
mv -T -- "$workspace" "$output"
