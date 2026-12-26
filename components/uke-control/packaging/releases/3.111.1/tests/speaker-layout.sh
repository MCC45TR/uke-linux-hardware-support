#!/bin/bash
# speaker-layout.sh KURAL.lua AD KANAL HARİTA [ek özellik]: yalıtılmış PipeWire, sahte hoparlör ve sahte ikinci çıkış.
# Çıktı: AD | hoparlör | ikinci çıkış | yeniden hoparlör (FL FR RL RR tepe). Harita "-" ise verilmez.
set -euo pipefail
rule=$(realpath "$1"); conf=$(dirname "$(realpath "$0")")/hook.conf; name=$2 ch=$3 map=$4 extra=${5:-}
tmp=$(mktemp -d /tmp/ses-XXXXXX); export XDG_RUNTIME_DIR=$tmp PIPEWIRE_RUNTIME_DIR=$tmp PIPEWIRE_REMOTE=pipewire-0 XDG_CONFIG_HOME=$tmp/config XDG_DATA_HOME=$tmp/data XDG_STATE_HOME=$tmp/state XDG_CACHE_HOME=$tmp/cache LC_ALL=C
unset DBUS_SESSION_BUS_ADDRESS
trap 'for p in ${play:-} ${wp:-} ${server:-};do kill "$p" 2>/dev/null || true;done; wait 2>/dev/null || true;rm -rf -- "$tmp"' EXIT
mkdir -p "$tmp"/{config/{pipewire/pipewire.conf.d,wireplumber/wireplumber.conf.d},data/wireplumber/scripts}
dest=alsa_output.platform-sound-uke.HiFi__Speaker__sink
cat >"$tmp/config/pipewire/pipewire.conf.d/99-test.conf" <<CONF
context.objects = [
 { factory = adapter args = { factory.name = support.null-audio-sink node.name = "$dest" media.class = "Audio/Sink" device.profile.name = "HiFi: Speaker: sink" api.alsa.path = "hw:POCOPadX1,1" audio.position = [ FL FR RL RR ] } }
 { factory = adapter args = { factory.name = support.null-audio-sink node.name = "control" media.class = "Audio/Sink" audio.position = [ FL FR RL RR ] } }
]
CONF
cp "$rule" "$tmp/data/wireplumber/scripts/uke-speaker.lua"; cp "$conf" "$tmp/config/wireplumber/wireplumber.conf.d/99-uke.conf"
perl -e 'my $c=shift; binmode STDOUT; my $s=""; for my $n(0..47999){ $s.=pack("s<",sprintf("%.0f",1000*(1+$_)*sin(3.14159265358979*$n/24))) for 0..$c-1 } print $s for 1..12' "$ch" >"$tmp/in"
pipewire >"$tmp/pw.log" 2>&1 & server=$!; for i in {1..50};do [ -S "$tmp/pipewire-0" ]&&break;sleep .1;done
wireplumber -p policy >"$tmp/wp.log" 2>&1 & wp=$!; sleep 1
m=(); [ "$map" = - ] || m=(--channel-map "$map")
pw-cat --raw -p --target "$dest" --rate 48000 --channels "$ch" "${m[@]}" --format s16 -P "{ node.name=PLAY $extra }" - <"$tmp/in" >"$tmp/play.log" 2>&1 & play=$!; sleep .8
pw-dump >"$tmp/o"; id=$(jq -er '.[]|select(.info.props["node.name"]=="PLAY")|.id' "$tmp/o") || { echo "$name | akış yok: $(head -1 "$tmp/play.log")"; exit 1; }
peaks(){ { timeout 1.2 pw-cat -r -P "{ stream.capture.sink = true }" --target "$1" --raw --format s16 --channels 4 --channel-map FL,FR,RL,RR --rate 48000 - || true; } | od -An -v -t d2 -w8|awk 'NF==4{for(i=1;i<=4;i++)if($i>m[i])m[i]=$i}END{printf "%d %d %d %d",m[1],m[2],m[3],m[4]}'; }
serial(){ jq -r --arg n "$1" '.[]|select(.info.props["node.name"]==$n)|.info.props["object.serial"]' "$tmp/o"; }
a=$(peaks "$dest"); pw-metadata -n default "$id" target.object "$(serial control)" Spa:Id >/dev/null; sleep .4; b=$(peaks control)
pw-metadata -n default "$id" target.object "$(serial $dest)" Spa:Id >/dev/null; sleep .4; c=$(peaks "$dest")
echo "$name | $a | $b | $c"; grep -E '^[EW]' "$tmp/wp.log" | grep -i 'uke-speaker\|lua' | head -3 || true
