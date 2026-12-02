#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
tool=$(realpath -e -- "${1:?profile tool}")
manifest=$(realpath -e -- "${2:?profile manifest}")
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
bash -n "$tool"
jq -e '
    .schema_version==1 and .device=="uke" and .soc=="SM7675" and
    .release=="OS4.0.4.0.XOZCNXM" and (.images|length)==22 and
    (.images|map(.name)|unique|length)==22 and (.files|length)==96 and
    (.files|map(.target_path)|unique|length)==96 and
    all(.files[];
        (.image=="modem" or .image=="bluetooth" or .image=="dsp") and
        (.source_path|test("^[A-Za-z0-9_.]+(/[A-Za-z0-9_.]+)*$")) and
        (.target_path|test("^[A-Za-z0-9_.]+(/[A-Za-z0-9_.]+)*$")) and
        (.source_path|split("/")|all(.!="." and .!="..")) and
        (.target_path|split("/")|all(.!="." and .!="..")) and
        (.sha256|test("^[a-f0-9]{64}$")) and .bytes>0) and
    ([.files[].target_path|select(test("^adsp(_dtb)?[.](mdt|b[0-9]{2})$"))]|length)==56 and
    any(.files[];.target_path=="adsp.b24") and
    all(.files[];.target_path!="adsp.b25")
' "$manifest" >/dev/null
[[ $("$tool" --version) == 1.2.1 ]]
[[ $("$tool" status 7.3.6-53-unstable) == '7.3.6-53-unstable: packaged firmware' ]]
reject() {
    if "$tool" "$@" >/dev/null 2>&1; then
        printf 'Unexpected acceptance of %s\n' "$1" >&2
        exit 1
    fi
}
"$tool" check-remove
reject status ../../etc
reject verify "$work/absent"
mkdir "$work/tree"
touch "$work/tree/adsp.b25"
reject verify "$work/tree"
[[ -e $work/tree/adsp.b25 ]]
touch "$work/archive.zip"
ln -s "$work/absent" "$work/occupied"
reject stage "$work/archive.zip" "$work/occupied"
[[ -L $work/occupied && ! -e $work/absent ]]
reject stage "$work/archive.zip" "$work/unused"
[[ ! -e $work/unused ]]
truncate -s "$(jq -er .archive.bytes "$manifest")" "$work/archive.zip"
reject stage "$work/archive.zip" "$work/unused"
[[ ! -e $work/unused ]]
[[ $(find "$work" -maxdepth 1 -name '.uke-firmware.*' -print -quit) == '' ]]

# Reuse the production slot parser and cohort decision with controlled readers.
(
    source "$tool"
    [[ $(slot_suffix 'root=PARTLABEL=userdata androidboot.slot_suffix=_a quiet') == _a ]]
    [[ $(slot_suffix 'quiet androidboot.slot_suffix=_b') == _b ]]
    if slot_suffix 'androidboot.slot_suffix=_a androidboot.slot_suffix=_b'; then exit 1; fi
    if slot_suffix 'androidboot.slot_suffix=_c'; then exit 1; fi
    if slot_suffix 'quiet'; then exit 1; fi
    stock_slot=_b
    stock_device() {
        [[ $1 == *_b ]] || return 2
        printf '%s\n' "$1"
    }
    stock_prefix_matches() {
        [[ $2 == "$1"_b && $2 != "$mismatch" ]]
    }
    mismatch=''
    stock_profile
    for mismatch in abl_b hyp_b aop_b tz_b; do
        result=0
        stock_profile || result=$?
        if [[ $mismatch == abl_b ]]; then [[ $result == 1 ]]
        else [[ $result == 2 ]]; fi
    done
)

# Removing integration from a running OS4 profile would mix ADSP and SSC.
(
    source "$tool"
    auto_state=$work/auto
    firmware_path=$work/kernel-path
    updates=$work/updates
    mkdir -p "$auto_state/selected" "$updates"
    printf '%s' "$auto_state/selected" > "$firmware_path"
    if (check_removal >/dev/null 2>&1); then exit 1; fi
    : > "$firmware_path"
    check_removal
)
