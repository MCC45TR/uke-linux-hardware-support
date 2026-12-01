#!/usr/bin/bash
# SPDX-License-Identifier: MIT
# Import only the immutable firmware selections of the supported Uke OTA.
set -Eeuo pipefail
export LC_ALL=C PATH=/usr/sbin:/usr/bin:/sbin:/bin
umask 077

case $(realpath -e -- "${BASH_SOURCE[0]}") in
    */src/firmware-profile.sh)
        component=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)
        manifest=$component/manifests/os4-firmware-profile.json
        ;;
    *) manifest=/usr/share/uke-firmware-profiles/os4-firmware-profile.json ;;
esac

die() { printf 'uke-firmware-profile: %s\n' "$*" >&2; exit 1; }
usage() {
    cat <<'HELP'
Usage: uke-firmware-profile stage OTA.zip NEW_DIRECTORY
       uke-firmware-profile verify DIRECTORY
       uke-firmware-profile early-adsp DIRECTORY NEW_ARCHIVE.tar
       sudo uke-firmware-profile enable OTA.zip INACTIVE_KERNEL_RELEASE
       sudo uke-firmware-profile disable INACTIVE_KERNEL_RELEASE
       uke-firmware-profile status KERNEL_RELEASE
       uke-firmware-profile --version

Stage verifies and extracts the local OS4.0.4.0.XOZCNXM firmware ZIP.
The current Fedora firmware continues to be supplied by uke-firmware.
No stock images are flashed by this tool.
HELP
}

new_path() {
    [[ ! -e $1 && ! -L $1 ]] || die "Output already exists: $1"
    [[ -d $(dirname -- "$1") ]] || die "Output parent does not exist: $1"
}


check_identity() {
    local path=$1 bytes=$2 digest=$3 actual
    [[ -f $path && ! -L $path && $(stat -c %s -- "$path") == "$bytes" ]] ||
        die "Unexpected file or size: ${path##*/}"
    actual=$(sha256sum < "$path")
    [[ ${actual%% *} == "$digest" ]] || die "SHA-256 mismatch: ${path##*/}"
}

file_rows() {
    jq -er --arg selection "${1:-all}" '
        .files[] | select($selection!="legacy" or (.target_path | startswith("qcom/uke/cdsp/") | not)) |
        [.image,.source_path,.target_path,.bytes,.sha256] | @tsv' "$manifest"
}

profile_marker=.uke-os4-profile
profile_owner=OS4.0.4.0.XOZCNXM

tree_paths() {
    local tree=$1 selection=$2 recovery=${3:-false}
    [[ -d $tree && ! -L $tree ]] || die "Firmware directory is missing: $tree"
    if [[ $(find "$tree" ! -type d ! -type f -printf x -quit) ]]; then
        die 'Unexpected link or special file in firmware directory'
    fi
    if [[ $selection == installed ]]; then
        [[ -f $tree/$profile_marker && $(<"$tree/$profile_marker") == "$profile_owner" &&
           $(stat -c '%u:%a' -- "$tree/$profile_marker") == 0:644 ]] ||
            die 'The installed profile marker is missing or invalid'
    fi
    local expected actual
    expected=$(file_rows "$selection" | cut -f3 | sort)
    actual=$(find "$tree" -type f -printf '%P\n' | sort)
    if [[ $selection == installed ]]; then
        actual=$(sed '/^\.uke-os4-profile$/d' <<< "$actual")
    fi
    if [[ $recovery == true ]]; then
        [[ -z $(comm -13 <(printf '%s\n' "$expected") <(printf '%s\n' "$actual" | sed '/^$/d')) ]] ||
            die 'Unrelated files are present in the firmware directory'
    else
        [[ $expected == "$actual" ]] || die 'Firmware set differs'
    fi
}

verify_tree() {
    local tree=$1 selection=${2:-all} image source target bytes digest
    tree_paths "$tree" "$selection"
    while IFS=$'\t' read -r image source target bytes digest; do
        check_identity "$tree/$target" "$bytes" "$digest"
    done < <(file_rows "$selection")
}

check_space() {
    local parent=$1 needed=$2 available
    available=$(df -PB1 -- "$parent" | awk 'NR==2 {print $4}')
    [[ $available =~ ^[0-9]+$ ]] && ((available >= needed)) ||
        die 'Insufficient free space for staging and the working reserve'
}

stage_ota() (
    local input=$1 output=$2 work zip image bytes digest path source target
    local zip_size zip_sha
    output=$(realpath -e -- "$(dirname -- "$output")")/$(basename -- "$output")
    new_path "$output"
    [[ -f $input ]] || die 'The local OTA must be a regular file'
    read -r zip_size zip_sha < <(jq -er '.archive | [.bytes,.sha256] | @tsv' "$manifest")
    [[ $(stat -Lc %s -- "$input") == "$zip_size" ]] || die 'The local OTA size differs'
    # Budget the ZIP snapshot, largest expanded image, complete output and 512 MiB reserve.
    check_space "$(dirname -- "$output")" $((850 * 1024 * 1024))
    work=$(mktemp -d -- "$(dirname -- "$output")/.uke-firmware.XXXXXXXX")
    trap 'rm -rf -- "$work"' EXIT
    zip=$work/ota.zip
    head -c "$((zip_size + 1))" -- "$input" > "$zip"
    check_identity "$zip" "$zip_size" "$zip_sha"
    mkdir -m 755 -- "$work/tree"
    for image in modem bluetooth dsp; do
        read -r bytes digest < <(jq -er --arg image "$image" \
            '.images[]|select(.name==$image)|[.bytes,.sha256]|@tsv' "$manifest")
        path=$work/$image.img
        unzip -p "$zip" "firmware-update/$image.img" > "$path"
        check_identity "$path" "$bytes" "$digest"
        while IFS=$'\t' read -r source target bytes digest; do
            install -d -m 755 -- "$(dirname -- "$work/tree/$target")"
            if [[ $image == dsp ]]; then
                debugfs -R "cat /$source" "$path" > "$work/tree/$target"
            else
                # Read-only FAT access with no per-user or system mtools overrides.
                MTOOLSRC=/dev/null mtype -i "$path" "::/$source" > "$work/tree/$target"
            fi
            check_identity "$work/tree/$target" "$bytes" "$digest"
        done < <(jq -er --arg image "$image" \
            '.files[]|select(.image==$image)|[.source_path,.target_path,.bytes,.sha256]|@tsv' "$manifest")
        unlink "$path"
    done
    find "$work/tree" -type d -exec chmod 755 {} +
    find "$work/tree" -type f -exec chmod 644 {} +
    verify_tree "$work/tree"
    mv -T --no-copy --update=none-fail -- "$work/tree" "$output"
    printf 'Verified OS4.0.4.0.XOZCNXM firmware staged at %s\n' "$output"
)

early_adsp() (
    local tree=$1 output=$2 list archive
    output=$(realpath -e -- "$(dirname -- "$output")")/$(basename -- "$output")
    new_path "$output"
    verify_tree "$tree"
    check_space "$(dirname -- "$output")" $((550 * 1024 * 1024))
    archive=$(mktemp -- "$(dirname -- "$output")/.uke-early-adsp.XXXXXXXX")
    trap 'rm -f -- "$archive"' EXIT
    list=$(jq -er '.files[].target_path | select(test("^adsp(_dtb)?[.](mdt|b[0-9]{2})$"))' "$manifest")
    printf '%s\n' "$list" | tar -cf "$archive" --format=ustar --owner=0 --group=0 \
        --numeric-owner --mtime=@0 --mode=644 -C "$tree" --verbatim-files-from -T -
    mv -T --no-copy --update=none-fail -- "$archive" "$output"
    sha256sum -- "$output"
)


updates=/usr/lib/firmware/updates

kernel_release() {
    [[ $1 =~ ^[1-9][0-9]*\.[0-9]+\.[0-9]+-[1-9][0-9]*-unstable$ && ${#1} -le 64 ]] ||
        die 'Expected a Uke unstable kernel release'
}

verify_abi() {
    local release=$1 path=/usr/lib/modules/$1/config attestation
    local image_manifest=/usr/lib/senemos/kernel-updates/$1/manifest
    [[ -f $path && -f $image_manifest ]] || die 'Target kernel package is missing'
    grep -Fxq 'CONFIG_FW_LOADER=y' "$path"
    grep -Fxq 'CONFIG_QCOM_Q6V5_PAS=m' "$path"
    grep -Fxq 'CONFIG_EXTRA_FIRMWARE=""' "$path"
    # These source cohorts load ADSP and WLAN only after the real root is mounted.
    attestation=$(jq -er --arg abi "$release" '.deferred_firmware_kernels[$abi]' "$manifest") ||
        die 'Target kernel has no deferred firmware admission'
    check_identity "$image_manifest" "$(stat -c %s "$image_manifest")" "$attestation"
}

slot_preflight() {
    local release=$1 check_trial=${2:-true} current state
    [[ $EUID == 0 ]] || die 'Administrator authentication is required'
    [[ $(uname -m) == aarch64 ]] || die 'Expected an AArch64 Uke device'
    grep -zFxq 'xiaomi,uke' /sys/firmware/devicetree/base/compatible ||
        die 'Expected the Uke device tree'
    grep -zFxq 'qcom,sm7675' /sys/firmware/devicetree/base/compatible ||
        die 'Expected the Uke SM7675 device tree'
    current=$(uname -r)
    [[ $release != "$current" ]] || die 'Select an inactive kernel to keep the current boot coherent'
    if [[ $check_trial == true ]]; then
        [[ ! -s /sys/module/firmware_class/parameters/path || -z $(</sys/module/firmware_class/parameters/path) ]] ||
            die 'An override for firmware_class.path is already set'
    fi
    [[ $(stat -c '%u:%a:%F' "$updates") == '0:755:directory' && ! -L $updates ]] ||
        die 'Expected the original firmware updates directory'
    [[ ! -e $updates/$current && ! -L $updates/$current ]] ||
        die 'The running kernel must retain its packaged firmware as a fallback'
    state=$(uke-control update status --json)
    jq -e --arg active "$current" --arg trial "$release" --argjson check_trial "$check_trial" '
        .complete and .running_kernel==$active and
        .current_slot==.next_boot_slot and (.pending_slot_switch|not) and
        .kernel_approval.running_kernel_approved and
        .kernel_approval.accepted_kernel==$active and
        .kernel_approval.accepted_slot==.current_slot and
        (($check_trial|not) or
         ([.slots[] | select(.bootable) | .kernel_release] | sort)==([$active,$trial]|sort))
    ' <<< "$state" >/dev/null || die 'Verify the accepted boot and the requested trial state'
}

publish_profile() (
    local archive=$1 release=$2 work
    kernel_release "$release"
    [[ $EUID == 0 ]] || die 'Administrator authentication is required'
    exec 9>/run/lock/uke-firmware-profile.lock
    flock -n 9 || die 'Another profile operation is running'
    slot_preflight "$release"
    verify_abi "$release"
    new_path "$updates/$release"
    work=$(mktemp -d -- "$updates/.uke-publish.XXXXXXXX")
    trap 'rm -rf -- "$work"' EXIT
    stage_ota "$archive" "$work/profile"
    local cdsp=/usr/libexec/uke-cdsp-pogo-firmware
    "$cdsp" --verify-target "$release"
    "$cdsp" --verify-cdsp-overlay "$work/profile/qcom/uke/cdsp"
    printf '%s\n' "$profile_owner" > "$work/profile/$profile_marker"
    chmod 644 "$work/profile/$profile_marker"
    verify_tree "$work/profile" installed
    restorecon -R "$work/profile"
    sync -f "$work/profile"
    slot_preflight "$release"
    mv -T --no-copy --update=none-fail -- "$work/profile" "$updates/$release"
    sync -f "$updates"
    printf 'OS4 runtime firmware enabled for %s. Review the next slot with uke-control set-slot next --dry-run.\n' "$release"
)

remove_profile() (
    local release=$1 work
    kernel_release "$release"
    [[ $EUID == 0 ]] || die 'Administrator authentication is required'
    exec 9>/run/lock/uke-firmware-profile.lock
    flock -n 9 || die 'Another profile operation is running'
    slot_preflight "$release" false
    if [[ -e $updates/$release/$profile_marker ]]; then
        # Even a damaged trial can be removed from an accepted fallback boot.
        tree_paths "$updates/$release" installed true
    else
        verify_tree "$updates/$release" legacy
    fi
    work=$(mktemp -d -- "$updates/.uke-remove.XXXXXXXX")
    trap 'rm -rf -- "$work"' EXIT
    mv -T --no-copy -- "$updates/$release" "$work/profile"
    sync -f "$updates"
    printf 'Packaged runtime firmware selected for %s\n' "$release"
)

profile_status() {
    kernel_release "$1"
    if [[ -e $updates/$1 || -L $updates/$1 ]]; then
        if [[ -e $updates/$1/$profile_marker ]]; then
            verify_tree "$updates/$1" installed
            printf '%s: OS4.0.4.0.XOZCNXM runtime profile verified on disk\n' "$1"
        else
            verify_tree "$updates/$1" legacy
            printf '%s: OS4.0.4.0.XOZCNXM profile 1.0 verified on disk, with stock CDSP\n' "$1"
        fi
    else
        printf '%s: packaged firmware\n' "$1"
    fi
}

check_removal() {
    local dir digest expected
    expected=$(jq -er '.files[]|select(.target_path=="adsp.mdt")|.sha256' "$manifest")
    for dir in "$updates"/*-unstable; do
        [[ -d $dir && ! -L $dir ]] || continue
        if [[ -f $dir/$profile_marker && $(<"$dir/$profile_marker") == "$profile_owner" ]]; then
            die "Disable the firmware profile for ${dir##*/} before removing this package"
        fi
        if [[ -f $dir/adsp.mdt && ! -L $dir/adsp.mdt ]]; then
            digest=$(sha256sum < "$dir/adsp.mdt")
            [[ ${digest%% *} != "$expected" ]] ||
                die "Disable the firmware profile for ${dir##*/} before removing this package"
        fi
    done
}

case ${1:-} in
    --help|-h) [[ $# == 1 ]] || die 'Unexpected argument'; usage ;;
    --version) [[ $# == 1 ]] || die 'Unexpected argument'; printf '%s\n' 1.1.2 ;;
    stage) [[ $# == 3 ]] || die 'Expected an OTA and a new output directory'; stage_ota "$2" "$3" ;;
    verify) [[ $# == 2 ]] || die 'Expected a staged directory'; verify_tree "$2" ;;
    enable) [[ $# == 3 ]] || die 'Expected an OTA and inactive kernel release'; publish_profile "$2" "$3" ;;
    disable) [[ $# == 2 ]] || die 'Expected an inactive kernel release'; remove_profile "$2" ;;
    check-remove) [[ $# == 1 ]] || die 'Unexpected argument'; check_removal ;;
    status) [[ $# == 2 ]] || die 'Expected a kernel release'; profile_status "$2" ;;
    early-adsp) [[ $# == 3 ]] || die 'Expected a staged directory and new archive'; early_adsp "$2" "$3" ;;
    *) usage >&2; exit 64 ;;
esac
