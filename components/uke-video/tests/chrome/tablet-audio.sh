#!/usr/bin/bash
# SPDX-License-Identifier: MIT
# Read the active PipeWire/Pulse route of one Chrome audio service.
set -Eeuo pipefail
export LC_ALL=C

chrome_audio_snapshot() (
    set -Eeuo pipefail
    local pid=$1 check_pcm=false default start end input sink proof
    local fields='
        def positive: type=="number" and .>0 and floor==.;
        def automatic:
            (has("target.object")|not) or ."target.object"=="-1" or ."target.object" == -1;
        def audible:
            .mute==false and (.volume|type=="object" and length>0 and all(.[];.value|positive));
        def object:
            {serial:(.properties."object.serial"|tonumber),node:(.properties."object.id"|tonumber)}
            | select((.serial|positive) and (.node|positive));
    '
    [[ $pid =~ ^[1-9][0-9]*$ ]]
    if [[ ${2:-} == --pcm ]]; then check_pcm=true; fi
    read -r start _ </proc/uptime
    default=$(pactl get-default-sink)
    [[ -n $default ]]
    chrome_stream() {
        pactl -f json list sink-inputs | jq -cer --arg pid "$pid" "$fields"'
            [.[]|select(.properties."application.process.id"==$pid and
                        .properties."application.process.binary"=="chrome" and
                        .properties."application.name"=="Google Chrome" and .corked==false)] |
            select(length==1) | .[0] | select(audible and (.properties|automatic)) |
            select((.sink|type)=="number" and (.index|type)=="number") |
            object + {sink,index,volume}'
    }
    selected_sink() {
        pactl -f json list sinks | jq -cer --arg name "$default" "$fields"'
            [.[]|select(.name==$name)] | select(length==1) | .[0] |
            select(.state=="RUNNING" and audible) | .active_port as $port |
            select((.ports//[]) | length==0 or
                (map(select(.name==$port))|length==1 and
                  all(.[];.availability!="no" and .availability!="not available"))) |
            object + {index,volume,port:$port}'
    }
    input=$(chrome_stream)
    sink=$(selected_sink)
    proof=$(pw-dump --no-colors | jq -cer --arg pid "$pid" --argjson app "$input" \
        --argjson dest "$sink" --argjson check "$check_pcm" "$fields"'
        def node($n):
            [.[]|select(.type=="PipeWire:Interface:Node" and .id==$n.node)] |
            select(length==1) | .[0].info |
            select(.state=="running" and .props."object.serial"==$n.serial) | .props;
        select($app.sink==$dest.index) |
        node($app) as $stream | node($dest) as $speaker |
        select($stream."media.class"=="Stream/Output/Audio" and
               $stream."application.name"=="Google Chrome" and
               $stream."application.process.binary"=="chrome" and
               ($stream."application.process.id"|tostring)==$pid and ($stream|automatic) and
               $speaker."media.class"=="Audio/Sink") |
        [.[]|select(.type=="PipeWire:Interface:Link")|.info|select(."output-node-id"==$app.node)] |
        select(length>=2 and all(.[];
            ."input-node-id"==$dest.node and .state=="active" and
            (."output-port-id"|positive) and (."input-port-id"|positive)) and
            (map(."output-port-id")|unique|length)>=2 and
            (map(."input-port-id")|unique|length)>=2) |
        {stream:$app.serial,sink:$dest.serial,links:length,systemDefault:true,
         output:(if $dest.port=="[Out] HDMI1" then "HDMI1"
                 elif $dest.port=="[Out] Speaker" then "Speaker" else "Other" end)} |
        if $check then
            # Resolve only the two verified playback mappings on Uke.
            select(($speaker."alsa.card"|tostring)=="0" and
                $speaker."node.name"==("alsa_output.platform-sound-uke.HiFi__"+.output+"__sink")) |
            .device=($speaker."alsa.device"|tostring) |
            select((.output=="HDMI1" and .device=="0") or
                   (.output=="Speaker" and .device=="1"))
        else . end')
    [[ $(pactl get-default-sink) == "$default" && $(chrome_stream) == "$input" &&
       $(selected_sink) == "$sink" ]]
    read -r end _ </proc/uptime
    jq -ce --argjson start "$start" --argjson end "$end" '
        select($end>=$start and $end-$start<=2) | . + {start:$start,end:$end}' <<<"$proof"
)

uke_playback_status() {
    [[ $1 == 0 || $1 == 1 ]] || return 1
    local dir=/proc/asound/card0/pcm${1}p/sub0
    cat "$dir/hw_params" "$dir/status"
}

# Collapse the two read-only ALSA reports before any output crosses SSH.
uke_playback_sample() {
    local up
    read -r up _ </proc/uptime
    uke_playback_status "$1" | awk -F '[[:space:]]*:[[:space:]]*' -v at="$up" '
        /^(closed|no setup|error)( |$)/ {bad=1}
        NF>1 {
            n[$1]++
            split($2, words, /[[:space:]]+/)
            value[$1]=words[1]
        }
        END {
            if (bad || n["state"]!=1 || value["state"]!="RUNNING" ||
                n["trigger_time"]!=1 || value["trigger_time"]!~/^[0-9]+[.][0-9]+$/) exit 2
            count=split("owner_pid channels rate period_size buffer_size hw_ptr appl_ptr",names," ")
            if (!n["xrun_counter"]) value["xrun_counter"]="-"
            else if (n["xrun_counter"]!=1 || value["xrun_counter"]!~/^[0-9]+$/) exit 3
            for (i=1;i<=count;i++) {
                key=names[i]
                if (n[key]!=1 || value[key]!~/^[0-9]+$/ || (i<=5 && value[key]==0)) exit 4
            }
            print at, value["hw_ptr"], value["appl_ptr"], value["rate"], value["channels"],
                value["period_size"], value["buffer_size"], value["owner_pid"],
                value["trigger_time"], value["xrun_counter"]
        }'
}

uke_playback_delta() {
    awk '
        NF!=10 {exit 3}
        NR==1 {for(i=1;i<=NF;i++) old[i]=$i}
        NR==2 {
            for(i=4;i<=NF;i++) if ("k"$i != "k"old[i]) exit 4
            dt=$1-old[1]; hw=$2-old[2]; app=$3-old[3]; rate=$4; ch=$5
            if (dt<0.8 || dt>2 || hw<=0 || app<=0 || $6>$7) exit 5
            # Allow pointer alignment to the hardware period and queued buffer.
            limit=rate*.04+2*$6
            d=hw-rate*dt
            if (d>limit || d< -limit || hw-app>$7 || app-hw>$7) exit 6
            valid=1
        }
        END {
            if (!valid || NR!=2) exit 7
            printf "{\"seconds\":%.3f,\"rate\":%d,\"channels\":%d,\"hardwareFrames\":%.0f,\"applicationFrames\":%.0f}\n",dt,rate,ch,hw,app
        }'
}

chrome_playback_progress() (
    set -Eeuo pipefail
    local first last device before after delta
    first=$(chrome_audio_snapshot "$1" --pcm)
    device=$(jq -er .device <<<"$first")
    before=$(uke_playback_sample "$device")
    sleep 1
    after=$(uke_playback_sample "$device")
    delta=$(printf '%s\n%s\n' "$before" "$after" | uke_playback_delta)
    last=$(chrome_audio_snapshot "$1" --pcm)
    jq -enc --argjson a "$first" --argjson b "$last" --argjson pcm "$delta" '
        select(($a|del(.start,.end))==($b|del(.start,.end)) and
            $a.end<=$b.start and $b.end-$a.start<=5) |
        $a | del(.device) | .+{end:$b.end,pcm:$pcm}'
)

if [[ -z ${BASH_SOURCE[0]:-} || ${BASH_SOURCE[0]} == "$0" ]]; then
    probe=chrome_audio_snapshot
    if [[ ${1:-} == --pcm ]]; then probe=chrome_playback_progress; shift; fi
    [[ $# == 1 && $1 =~ ^[1-9][0-9]*$ ]] || { echo "Usage: $0 [--pcm] CHROME_AUDIO_PID" >&2; exit 2; }
    [[ $EUID -ne 0 && $UID -ge 1000 && $(uname -m) == aarch64 && $(getenforce) == Enforcing ]]
    grep -zFxq xiaomi,uke /proc/device-tree/compatible
    grep -zFxq qcom,sm7675 /proc/device-tree/compatible
    seat=$(loginctl show-seat seat0 -p ActiveSession --value)
    [[ -n $seat && $XDG_RUNTIME_DIR == /run/user/"$UID" ]]
    [[ -S "$XDG_RUNTIME_DIR"/pulse/native && -S "$XDG_RUNTIME_DIR"/pipewire-0 ]]
    export PULSE_SERVER="unix:$XDG_RUNTIME_DIR/pulse/native"
    export PIPEWIRE_RUNTIME_DIR="$XDG_RUNTIME_DIR" PIPEWIRE_REMOTE=pipewire-0
    cd "/proc/$1"
    check_owner() {
        [[ $(loginctl show-seat seat0 -p ActiveSession --value) == "$seat" &&
           $(loginctl show-session "$seat" -p User --value) == "$UID" &&
           $(loginctl show-session "$seat" -p LockedHint --value) == no &&
           $(stat -c%u .) == "$UID" && exe -ef /opt/google/chrome/chrome ]]
        grep -azEq -- '(^| )--utility-sub-type=audio[.]mojom[.]AudioService( |$)' cmdline
    }
    check_owner
    snapshot=$("$probe" "$1")
    check_owner
    printf '%s\n' "$snapshot"
fi
