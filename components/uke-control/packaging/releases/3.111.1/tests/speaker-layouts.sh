#!/bin/bash
# speaker-layouts.sh KURAL.lua: tüm düzenleri paralel ölçer.
d=$(dirname "$(realpath "$0")"); r=$1
while IFS='|' read -r n c m e; do printf '%s\0%s\0%s\0%s\0%s\0' "$r" "$n" "$c" "$m" "$e"; done <<'T' | xargs -0 -n5 -P14 bash "$d/speaker-layout.sh" | sort
01 mono|1|MONO|
02 mono haritasız|1|-|
03 stereo|2|FL,FR|
04 stereo haritasız|2|-|
05 2.1|3|FL,FR,LFE|
06 3.0|3|FL,FR,FC|
07 3.1|4|FL,FR,FC,LFE|
08 dört kanal|4|FL,FR,RL,RR|
09 5.1 arka|6|FL,FR,FC,LFE,RL,RR|
10 5.1 yan|6|FL,FR,FC,LFE,SL,SR|
11 7.1|8|FL,FR,FC,LFE,RL,RR,SL,SR|
12 4.0 arka orta|4|FL,FR,FC,RC|
13 yalnız FC|1|FC|
14 AUX|2|AUX0,AUX1|
15 yan dörtlü|4|FL,FR,SL,SR|
16 ters stereo|2|FR,FL|
20 mono dont-remix|1|MONO|stream.dont-remix=true
21 mono psd|1|MONO|channelmix.upmix-method=psd
22 mono upmix kapalı|1|MONO|channelmix.upmix=false
23 stereo dont-remix|2|FL,FR|stream.dont-remix=true
24 stereo upmix kapalı|2|FL,FR|channelmix.upmix=false
25 stereo psd|2|FL,FR|channelmix.upmix-method=psd
26 yalnız FL|1|FL|
27 yalnız RL|1|RL|
28 yalnız LFE|1|LFE|
29 3.1 upmix kapalı|4|FL,FR,FC,LFE|channelmix.upmix=false
30 mono exclusive|1|MONO|node.exclusive=true
T
