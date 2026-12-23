#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail
export LC_ALL=C
root=$(realpath -e "$1")
dir=$(mktemp -d)
trap 'rm -rf -- "$dir"' EXIT
cd "$dir"
helper=$root/usr/libexec/uke-control
unit=$root/usr/lib/systemd/system
list=$root/usr/share/uke-control/adsp-modules.list
test "$(wc -l <"$list")" = 50
test "$(awk '{print $4}' "$list"|sort -u|wc -l)" = 50
grep -Fxq 'Wants=uke-adsp-audio.service' "$unit/uke-userdata-accept.service.d/70-uke-adsp-audio.conf"
if grep -Eq '^(Requires|BindsTo|Before|After|Requisite)=' "$unit/uke-userdata-accept.service.d/70-uke-adsp-audio.conf"; then exit 1; fi
dropin=$unit/uke-ssc-root.service.d/60-uke-audio-decoders.conf
grep -Fxq 'Wants=uke-audio-decoders.service' "$dropin"
if grep -Eq 'uke-adsp-(prepare|audio)|run-adspuke' "$dropin"; then exit 1; fi
for u in uke-adsp-prepare.service uke-adsp-audio.service; do
    grep -Fxq 'Requisite=uke-userdata-accept.service' "$unit/$u"
    grep -Fxq 'After=uke-userdata-accept.service' "$unit/$u"
done
grep -Fxq 'Restart=no' "$unit/uke-adsp-audio.service"
sed '/^# Fixed production/,$d' "$helper/adsp-prepare" >gate
source gate
printf '%s\n' format=1 good_slot=0 good_release=fixture phase=stable candidate=- candidate_image=- staged_boot_id=- >state
accepted state 0 fixture
if accepted state 1 fixture || accepted state 0 stale; then exit 1; fi
for change in 's/phase=stable/phase=trial/' 's/candidate=-/candidate=next/'               '/good_slot=/d' '/good_slot=/p' '/format=/d' 's/staged_boot_id=-/staged_boot_id=id/'; do
    sed "$change" state >badstate
    if accepted badstate 0 fixture; then exit 1; fi
done
grep -Fxq 'ExecStart=/usr/libexec/uke-control/fastrpc-session audio' "$unit/uke-adsp-audio.service"
grep -Fxq "After=uke-adsp-prepare.service uke-ssc-root.service uke-ssc-sensors.service" "$unit/uke-adsp-audio.service"
for u in uke-adsp-audio.service uke-adsp-prepare.service run-adspuke.mount;do
    grep -Eq "^ConditionPathExists=.*/compute-cb@4/reg$" "$unit/$u"
done
grep -Fq 'noswap,nosuid,nodev,noexec' "$unit/run-adspuke.mount"
grep -Fxq 'DeviceAllow=/dev/disk/by-partlabel/dsp_a r' "$unit/uke-adsp-prepare.service"
grep -Fxq 'DeviceAllow=/dev/disk/by-partlabel/dsp_b r' "$unit/uke-adsp-prepare.service"
test ! -e "$root/run/adspuke/modules"
bash -n "$helper/adsp-prepare"
sed '/^# Fixed production/,$d' "$helper/adsp-prepare" >stage
echo 'stage fixture "$1" out' >>stage
truncate -s 67108864 fixture
while read -r block bytes hash file; do
    sum=$(head -c "$bytes" /dev/zero|sha256sum)
    echo "$block $bytes ${sum%% *} $file"
done <"$list" >synthetic
refuse() {
    if bash stage "$1" 2>/dev/null; then exit 1; fi
    test ! -e out
    test -z "$(find . -name 'out.*' -print -quit)"
}
refuse "$list"
sed '1d' synthetic >bad
refuse bad
sed '1s/^[0-9]*/16384/' synthetic >bad
refuse bad
sed '1s/ [^ ]*$/ ..\/bad.so/' synthetic >bad
refuse bad
sed '2s/ [^ ]*$/ AudioSphereModule.so.1/' synthetic >bad
refuse bad
bash stage synthetic
test "$(find out -type f -perm 0400|wc -l)" = 50
if bash stage synthetic; then exit 1; fi
mv out good
last=$(tail -1 synthetic|cut -d' ' -f1)
printf X | dd of=fixture bs=4096 seek="$last" conv=notrunc status=none
refuse synthetic
printf '\xff\xf1\x4c\x80\x01\x1f\xfc\x00' >synthetic.aac
"$helper/adsp-stream" --validate synthetic.aac
printf '\0' >>synthetic.aac
if "$helper/adsp-stream" --validate synthetic.aac; then exit 1; fi
printf 'fLaC\x80\x00\x00\x22\x00\x40\x00\x40\0\0\0\0\0\0\x0b\xb8\x02\xf0' >synthetic.flac
truncate -s 42 synthetic.flac
printf '\xff\xf8\0\0\0\0' >>synthetic.flac
"$helper/adsp-stream" --validate synthetic.flac
truncate -s 44 synthetic.flac
if "$helper/adsp-stream" --validate synthetic.flac; then exit 1; fi
echo UKE_AUDIO_PD_INTEGRATION_OK
