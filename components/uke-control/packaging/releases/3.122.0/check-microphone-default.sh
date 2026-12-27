#!/usr/bin/bash
# SPDX-License-Identifier: MIT
# Run the installed policy with synthetic inputs only. Never force its hook.
lib=$(realpath -e "$1")
modules=$(realpath -e "$2")
wpdata=$(realpath -e "$3")
set -euo pipefail
umask 077
dir=/tmp
t=$(mktemp -d "$dir"/uke-private-audio.XXXXXXXX)
echo "Isolated routing check"
cd "$t"
export XDG_RUNTIME_DIR=$t XDG_CONFIG_HOME=$t/config XDG_DATA_HOME=$t/data XDG_STATE_HOME=$t/state XDG_CACHE_HOME=$t/cache PIPEWIRE_RUNTIME_DIR=$t WIREPLUMBER_STATE_DIR=$t/state HOME=$t
unset DBUS_SESSION_BUS_ADDRESS PIPEWIRE_REMOTE
export PIPEWIRE_CORE=uke-synthetic PIPEWIRE_REMOTE=uke-synthetic
cleanup(){
  for task in ${client:-} ${wp:-} ${synth:-} ${server:-}; do kill "$task" 2>/dev/null || :;done
  wait || :
  cd /
  test "${t%.*}" = "$dir/uke-private-audio" && rm -rf --one-file-system -- "$t"
}
trap cleanup EXIT
mkdir -p "$XDG_CONFIG_HOME"/{wireplumber/wireplumber.conf.d,pipewire/pipewire.conf.d}
export WIREPLUMBER_MODULE_DIR="$lib/wireplumber-0.5:$modules" LADSPA_PATH="$lib/ladspa"
mkdir -p "$XDG_DATA_HOME"/wireplumber/scripts/
cp "$wpdata"/scripts/uke-microphone.lua "$XDG_DATA_HOME"/wireplumber/scripts/
cp "$wpdata"/wireplumber.conf.d/96-uke-microphone-policy.conf "$XDG_CONFIG_HOME"/wireplumber/wireplumber.conf.d/
cat >"$XDG_CONFIG_HOME"/wireplumber/wireplumber.conf.d/99-fixture.conf <<'CONF'
wireplumber.profiles = { main = {
 hardware.audio = disabled
 hardware.bluetooth = disabled
 hardware.video-capture = disabled
 support.dbus = disabled
} }
CONF
cat >config/pipewire/pipewire.conf.d/10-test.conf <<'PW'
context.objects = [
  { factory = adapter args = {
    factory.name = support.null-audio-sink
    node.name = fixture-output
    media.class = Audio/Sink
    audio.position = [ FL FR ]
    object.linger = true
  } }
]
context.properties = { core.name = uke-synthetic }
PW
pipewire >pw.log 2>&1 & server=$!
for retry in {1..100}; do test ! -S "$t/uke-synthetic" || break; sleep .1;done
test -S "$t/uke-synthetic"
timeout 55 pw-cat --playback --raw --rate=48000 --channels=4 --channel-map=AUX0,AUX1,AUX2,AUX3 --format=f32 --properties='{ node.name="alsa_input.platform-sound-uke.HiFi__Mic__source" device.api="alsa" alsa.card_name="POCO-Pad-X1" alsa.components="mic:uke-4ch-v4 kernel:7.4.0-21-senemos-development" media.class="Audio/Source" audio.channels=4 audio.position=[ "AUX0", "AUX1", "AUX2", "AUX3" ] node.always-process=false }' - </dev/zero >source.log 2>&1 & synth=$!
sleep .2
wireplumber >wp.log 2>&1 & wp=$!
for retry in {1..100}; do
  pw-dump | jq -e '[.[]|select(.type=="PipeWire:Interface:Node" and .info.props["uke.microphone.internal"]==true)]|length==11' >/dev/null && break
  sleep .1
done
sleep .5
pw-dump >idle-all.json
jq -e '[.[]|select(.type=="PipeWire:Interface:Device" and (.info.props["device.api"]=="alsa" or .info.props["device.api"]=="v4l2"))]|length==0' idle-all.json
jq -e '[.[]|select(.type=="PipeWire:Interface:Node" and .info.props["media.class"]=="Audio/Source" and .info.props["uke.microphone.internal"]!=true)|.info.props["node.name"]]==["alsa_input.platform-sound-uke.HiFi__Mic__source"]' idle-all.json
jq -e '[.[]|select(.type=="PipeWire:Interface:Node" and .info.props["uke.microphone.internal"]==true)] | length==11 and all(.info.state=="suspended")' idle-all.json
jq -e 'any(.[]; .info.props["node.name"]=="uke.mic.speech.array.agc-on")' idle-all.json
echo UKE_MICROPHONE_DEFAULT_POLICY_OK
