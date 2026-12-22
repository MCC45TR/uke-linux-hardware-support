#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail
root=$(realpath -e "$1")
script=$root/usr/libexec/uke-control/audio-decoders
units=$root/usr/lib/systemd/system
test -d "$root/usr/share/uke-control/fastrpc-root/usr/lib/qcom/audio"
test "$(stat -c %a "$root/usr/share/uke-control/fastrpc-root/usr/lib/qcom/audio")" = 700
test -z "$(find "$root" -name '*_dec_module.so.1' -print -quit)"
grep -Fxq 'DeviceAllow=/dev/disk/by-partlabel/dsp_b r' "$units/uke-audio-decoders.service"
grep -Fxq 'BindReadOnlyPaths=-/run/uke-ssc/fedora/audio-decoders:/usr/lib/qcom/audio' "$units/uke-ssc-root.service.d/60-uke-audio-decoders.conf"
bash -n "$script"
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
cd "$tmp"
# Exercise the installed extraction and refusal paths with public synthetic data.
truncate -s 67108864 fixture
truncate -s 271832 aac
truncate -s 41720 flac
echo -n aac | dd of=aac conv=notrunc status=none
echo -n flac | dd of=flac conv=notrunc status=none
dd if=aac of=fixture bs=4096 seek=1354 conv=notrunc status=none
dd if=flac of=fixture bs=4096 seek=2233 conv=notrunc status=none
sed '/^# No paths/,$d' "$script" > run
echo 'stage_modules fixture result' >>run
bash run
test ! -e result
sed -i -e "s/^[0-9a-f]\{64\}  aac_/$(sha256sum aac|cut -d' ' -f1)  aac_/" \
       -e "s/^[0-9a-f]\{64\}  flac_/$(sha256sum flac|cut -d' ' -f1)  flac_/" run
bash run
cmp aac result/aac_dec_module.so.1
cmp flac result/flac_dec_module.so.1
test "$(stat -c %a result/aac_dec_module.so.1)" = 400
if bash run; then exit 1; fi
mv result verified
for at in 1354 2233; do
    dd if=/dev/zero of=fixture bs=4096 seek="$at" count=1 conv=notrunc status=none
    bash run
    test ! -e result
    dd if=aac of=fixture bs=4096 seek=1354 conv=notrunc status=none
done
test -z "$(find . -name 'result.*' -print -quit)"
echo UKE_LOCAL_AUDIO_DECODER_CHECK_OK
