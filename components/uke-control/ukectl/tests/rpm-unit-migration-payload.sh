#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

[[ $# == 3 ]]
crate=$(realpath "$1")
payload=$(realpath "$2")
spec=$(realpath "$3")
work=$(mktemp -d)
trap 'find "$work" -depth -delete' EXIT
helper=/usr/libexec/uke-control/rpm-unit-migration
binary=$payload$helper
test -x "$binary"
readelf -h "$binary" > "$work/header"
grep -F AArch64 "$work/header"
readelf -d "$binary" > "$work/linkage"
if grep -F libstdc++ "$work/linkage"; then exit 1; fi
status=0
"$binary" restore ssc > "$work/refusal" 2>&1 || status=$?
test "$status" -eq 1
grep -Fx 'Uke Control service migration: This setting requires root; use sudo uke-control' "$work/refusal"

rpmspec -P "$spec" > "$work/spec"
awk -v helper="$helper" '
    /^%/ { section=$1 }
    /^# UKE_CONTROL_(SSC|ADAPTIVE|BATTERY|CHARGE)_(SAVE|RESTORE)_BEGIN$/ {
        split($2, parts, "_")
        profile=tolower(parts[3])
        phase=parts[4]
        if (seen[profile, phase]++) exit 1
        if (phase == "SAVE") {
            if (section != "%pre") exit 1
            if (getline != 1 || $0 != "if [ -x " helper " ]; then") exit 1
            if (getline != 1 || $0 != "    " helper " save " profile " \"$1\"") exit 1
            if (getline != 1 || $0 != "    exit $?") exit 1
            if (getline != 1 || $0 != "fi") exit 1
            if (getline != 1 || $0 != "phase=save") exit 1
        } else {
            if (section != "%posttrans") exit 1
            if (getline != 1 || $0 != helper " restore " profile) exit 1
            if (getline != 1 || $0 != "# UKE_CONTROL_" toupper(profile) "_RESTORE_END") exit 1
        }
    }
    END { if (length(seen) != 8) exit 1 }
' "$work/spec"

awk -v helper="$helper" '
    BEGIN {
        section_of["SAVE"]="%pre"
        section_of["RESTORE"]="%posttrans"
        section_of["PREUN_SAVE"]="%preun"
        section_of["POSTUN_RESTORE"]="%postun"
    }
    /^%/ { section=$1 }
    /^# UKE_CONTROL_(POGO|SPEAKER|MOTION)_(SAVE|RESTORE|PREUN_SAVE|POSTUN_RESTORE)_BEGIN$/ {
        split($2, parts, "_")
        profile=tolower(parts[3])
        phase=parts[4]
        if (parts[5] != "BEGIN") phase=phase "_" parts[5]
        if (seen[profile, phase]++ || section_of[phase] != section) exit 1
        if (phase == "RESTORE") {
            if (getline != 1 || $0 != helper " restore " profile) exit 1
            if (getline != 1 || $0 != "# UKE_CONTROL_" toupper(profile) "_RESTORE_END") exit 1
            next
        }
        if (phase == "SAVE") action="save " profile
        else if (phase == "PREUN_SAVE") action="save-upgrade " profile " \"$1\""
        else action="restore-upgrade " profile " \"$1\""
        if (getline != 1 || $0 != "if [ -x " helper " ] && " helper " supports " profile " >/dev/null 2>&1; then") exit 1
        if (getline != 1 || $0 != "    " helper " " action) exit 1
        if (getline != 1 || $0 != "    exit $?") exit 1
        if (getline != 1 || $0 != "fi") exit 1
    }
    $0 == helper " coldplug power-supplies || :" {
        if (section != "%post") exit 1
        coldplug++
    }
    END {
        if (length(seen) != 10 || coldplug != 1) exit 1
    }
' "$work/spec"
awk -v helper="$helper" '
    /^%/ { section=$1 }
    /^# UKE_CONTROL_NFC_RULE_RELOAD$/ {
        if (section != "%posttrans" || getline != 1 || $0 != helper " coldplug nfc-rules || :") exit 1
        nfc++
    }
    /^# UKE_CONTROL_(TRANSFER|LEGACY_BLUETOOTH|LEGACY_TOUCHSCREEN)_(SAVE|RESTORE)_BEGIN$/ {
        if ($0 ~ /_TRANSFER_/) profile="transfer"
        else if ($0 ~ /_BLUETOOTH_/) profile="legacy-bluetooth"
        else profile="legacy-touchscreen"
        save=($0 ~ /_SAVE_/)
        if (seen[profile, save]++) exit 1
        if (save) {
            if (section != "%pre") exit 1
            if (getline != 1 || $0 != "if [ -x " helper " ] && " helper " supports " profile " >/dev/null 2>&1; then") exit 1
            if (getline != 1 || $0 != "    " helper " save " profile) exit 1
            if (getline != 1 || $0 != "    exit $?") exit 1
            if (getline != 1 || $0 != "fi") exit 1
        } else if (section != "%posttrans" || getline != 1 || $0 != helper " restore " profile) exit 1
    }
    END { if (length(seen) != 6 || nfc != 1) exit 1 }
' "$work/spec"
for profile in pogo speaker motion transfer legacy-bluetooth legacy-touchscreen; do
    "$binary" supports "$profile"
done

cd "$crate"
cargo test --offline --release --lib rpm_unit_migration
printf '%s\n' 'RPM service migration matches four payload paths, first-upgrade fallback and native journal tests.'
printf '%s\n' 'RPM Pogo, Speaker, Motion and power supply hooks match the native helper and support the first upgrade.'
printf '%s\n' 'RPM package ownership, legacy Bluetooth and touchscreen migration and targeted NFC reload use the native helper.'
