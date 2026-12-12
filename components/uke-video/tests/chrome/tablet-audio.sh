#!/usr/bin/bash
# SPDX-License-Identifier: MIT
# Read the active PipeWire/Pulse route of one Chrome audio service.
set -Eeuo pipefail
export LC_ALL=C

chrome_audio_snapshot() (
    set -Eeuo pipefail
    local pid=$1 default start end input sink proof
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
        --argjson dest "$sink" "$fields"'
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
                 elif $dest.port=="[Out] Speaker" then "Speaker" else "Other" end)}')
    [[ $(pactl get-default-sink) == "$default" && $(chrome_stream) == "$input" &&
       $(selected_sink) == "$sink" ]]
    read -r end _ </proc/uptime
    jq -ce --argjson start "$start" --argjson end "$end" '
        select($end>=$start and $end-$start<=2) | . + {start:$start,end:$end}' <<<"$proof"
)

if [[ -z ${BASH_SOURCE[0]:-} || ${BASH_SOURCE[0]} == "$0" ]]; then
    [[ $# == 1 && $1 =~ ^[1-9][0-9]*$ ]] || { echo "Usage: $0 CHROME_AUDIO_PID" >&2; exit 2; }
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
    snapshot=$(chrome_audio_snapshot "$1")
    check_owner
    printf '%s\n' "$snapshot"
fi
