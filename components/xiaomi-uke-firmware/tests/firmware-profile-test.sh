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
[[ $("$tool" --version) == 1.1.1 ]]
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
