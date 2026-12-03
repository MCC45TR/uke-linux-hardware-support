#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
[[ $# == 2 ]] || { printf 'Usage: %s SCRIPT COMPONENT_CONFIG\n' "$0" >&2; exit 64; }

scratch=$(mktemp -d)
pipewire_pid=
wireplumber_pid=
default_pid=
pinned_pid=
capture_default_pid=
capture_pinned_pid=
cleanup() {
    local result=$?
    if (( result != 0 )) && [[ -n $pipewire_pid ]]; then
        timeout 2s wpctl status -n >&2 || :
        grep -Ei 'playback.fallback|default-nodes|failed.*script' "$scratch/wireplumber.log" | tail -n 18 >&2 || :
    fi
    for pid in "$capture_pinned_pid" "$capture_default_pid" "$pinned_pid" "$default_pid" "$wireplumber_pid" "$pipewire_pid"; do
        if [[ -n $pid ]]; then kill "$pid" 2>/dev/null || :; fi
    done
    wait 2>/dev/null || :
    if (( result != 0 )); then
        tail -n 35 "$scratch/"*.log >&2 || :
    fi
    find "$scratch" -depth -delete
}
trap cleanup EXIT

export XDG_RUNTIME_DIR=$scratch/runtime
export XDG_CONFIG_HOME=$scratch/user-config
export XDG_STATE_HOME=$scratch/state
export XDG_DATA_HOME=$scratch/data
export XDG_CACHE_HOME=$scratch/cache
export PIPEWIRE_RUNTIME_DIR=$XDG_RUNTIME_DIR
export PIPEWIRE_REMOTE=pipewire-0
export PIPEWIRE_CONFIG_DIR=/usr/share/pipewire
export PIPEWIRE_DEBUG=0
export WIREPLUMBER_CONFIG_DIR=$scratch/wireplumber
export WIREPLUMBER_DATA_DIR=$scratch/data/wireplumber:/usr/share/wireplumber
export DBUS_SESSION_BUS_ADDRESS=unix:path=$scratch/no-session-bus
export DBUS_SYSTEM_BUS_ADDRESS=unix:path=$scratch/no-system-bus
install -d -m700 "$XDG_RUNTIME_DIR"
install -Dm644 /usr/share/wireplumber/wireplumber.conf "$WIREPLUMBER_CONFIG_DIR/wireplumber.conf"
install -Dm644 "$1" "$XDG_DATA_HOME/wireplumber/scripts/uke-playback-fallback.lua"
install -Dm644 "$2" "$WIREPLUMBER_CONFIG_DIR/wireplumber.conf.d/97-uke-playback-fallback.conf"
cat > "$WIREPLUMBER_CONFIG_DIR/wireplumber.conf.d/99-fixture.conf" <<'CONF'
wireplumber.profiles = {
  main = {
    hardware.audio = disabled
    hardware.bluetooth = disabled
    hardware.video-capture = disabled
  }
}
CONF

await() {
    for ((attempt=0; attempt<80; attempt++)); do
        if "$@"; then return; fi
        sleep 0.05
    done
    printf 'Timed out waiting for %s\n' "$*" >&2
    return 1
}
node_id() {
    pw-dump 2>/dev/null | jq -er --arg name "$1" \
        'first(.[] | select(.type == "PipeWire:Interface:Node" and .info.props["node.name"] == $name) | .id)'
}
has_node() { node_id "$1" >/dev/null; }
default_is() {
    wpctl inspect @DEFAULT_AUDIO_SINK@ 2>/dev/null | grep -F -- "node.name = \"$1\"" >/dev/null
}
linked_to() {
    pw-dump 2>/dev/null | jq -e --arg stream "$1" --arg sink "$2" '
        def node_id($name):
          first(.[] | select(.type == "PipeWire:Interface:Node" and .info.props["node.name"] == $name) | .id);
        node_id($stream) as $from | node_id($sink) as $to |
        any(.[]; .type == "PipeWire:Interface:Link" and .info["output-node-id"] == $from and
          .info["input-node-id"] == $to and .info.state == "active")
    ' >/dev/null
}
add_sink() {
    pw-cli create-node adapter \
        "{ factory.name = support.null-audio-sink node.name = $1 media.class = Audio/Sink object.linger = true audio.position = [ FL FR ] priority.session = $2 }" >/dev/null
    await has_node "$1"
}
remove_node() { pw-cli destroy "$(node_id "$1")" >/dev/null; }
start_manager() {
    WIREPLUMBER_DEBUG=3 wireplumber >>"$scratch/wireplumber.log" 2>&1 &
    wireplumber_pid=$!
}
stop_manager() {
    kill "$wireplumber_pid"
    wait "$wireplumber_pid"
    wireplumber_pid=
}
stream_volume() { wpctl get-volume "$1" 2>>"$scratch/wpctl.log"; }

pipewire -c pipewire.conf >"$scratch/pipewire.log" 2>&1 &
pipewire_pid=$!
await test -S "$XDG_RUNTIME_DIR/$PIPEWIRE_REMOTE"

start_manager
add_sink fixture_internal 600
add_sink fixture_displayport 200
add_sink fixture_usb 100
add_sink fixture_pinned_sink 50
await default_is fixture_internal
if grep -E 'Registered hook uke/(playback|capture)-fallback' "$scratch/wireplumber.log"; then
    printf '%s\n' 'Unconfigured fallback registered an event hook' >&2
    exit 1
fi

stop_manager
printf '%s\n' 'uke.playback-fallback = [ "fixture_usb" "fixture_displayport" "fixture_internal" ]' \
    > "$WIREPLUMBER_CONFIG_DIR/wireplumber.conf.d/98-fallback-list.conf"
start_manager
await default_is fixture_usb

pw-play --raw -P '{ node.name = fixture_stream }' - </dev/zero >"$scratch/stream.log" 2>&1 &
default_pid=$!
pw-play --raw --target fixture_pinned_sink -P '{ node.name = fixture_pinned }' - </dev/zero >"$scratch/pinned.log" 2>&1 &
pinned_pid=$!
await linked_to fixture_stream fixture_usb
await linked_to fixture_pinned fixture_pinned_sink
stream_id=$(node_id fixture_stream)
wpctl set-volume "$stream_id" 0.41 2>>"$scratch/wpctl.log"
[[ $(stream_volume "$stream_id") == 'Volume: 0.41' ]]

remove_node fixture_usb
await default_is fixture_displayport
await linked_to fixture_stream fixture_displayport
await linked_to fixture_pinned fixture_pinned_sink
add_sink fixture_usb 100
await default_is fixture_usb
await linked_to fixture_stream fixture_usb
[[ $(node_id fixture_stream) == "$stream_id" && $(stream_volume "$stream_id") == 'Volume: 0.41' ]]

# Choose two manual defaults in order. The older one remains preferred when
# the more recent device disappears, even when the fallback list picks USB.
wpctl set-default "$(node_id fixture_internal)" 2>>"$scratch/wpctl.log"
await default_is fixture_internal
wpctl set-default "$(node_id fixture_displayport)" 2>>"$scratch/wpctl.log"
await default_is fixture_displayport
await linked_to fixture_stream fixture_displayport
remove_node fixture_displayport
await default_is fixture_internal
await linked_to fixture_stream fixture_internal
add_sink fixture_displayport 200
await default_is fixture_displayport
await linked_to fixture_stream fixture_displayport
await linked_to fixture_pinned fixture_pinned_sink
[[ $(node_id fixture_stream) == "$stream_id" && $(stream_volume "$stream_id") == 'Volume: 0.41' ]]

# Exhaust both the manual history and the configured list. The other
# available sink remains usable and no longer depends on this selection hook.
remove_node fixture_internal
remove_node fixture_usb
remove_node fixture_displayport
await default_is fixture_pinned_sink
await linked_to fixture_stream fixture_pinned_sink

printf '%s\n' 'Isolated WirePlumber playback fallback, reconnect, manual history, pinned routing and stream gain passed.'

add_source() {
    pw-cli create-node adapter \
        "{ factory.name = support.null-audio-sink node.name = $1 media.class = Audio/Source/Virtual object.linger = true audio.position = [ MONO ] priority.session = $2 adapter.auto-port-config = { mode = dsp monitor = true position = preserve } }" >/dev/null
    await has_node "$1"
}
source_is() {
    wpctl inspect @DEFAULT_AUDIO_SOURCE@ 2>/dev/null | grep -F -- "node.name = \"$1\"" >/dev/null
}
source_count() {
    pw-dump 2>/dev/null | jq -e --arg name "$1" --argjson count "$2" \
        '[.[] | select(.type == "PipeWire:Interface:Node" and .info.props["node.name"] == $name)] | length == $count' >/dev/null
}

add_source fixture_stock_mic 900
add_source fixture_usb_mic 100
add_source fixture_internal_mic 200
add_source fixture_pinned_mic 50
await source_is fixture_stock_mic
stop_manager
printf '%s\n' 'uke.capture-fallback = [ "fixture_pinned_sink" "fixture_usb_mic" "fixture_internal_mic" ]' \
    > "$WIREPLUMBER_CONFIG_DIR/wireplumber.conf.d/98-capture-list.conf"
start_manager
await source_is fixture_usb_mic
await default_is fixture_pinned_sink

pw-record --raw --rate 48000 --channels 1 --channel-map MONO \
    -P '{ node.name = fixture_recorder }' - >/dev/null 2>"$scratch/capture.log" &
capture_default_pid=$!
pw-record --raw --rate 48000 --channels 1 --channel-map MONO --target fixture_pinned_mic \
    -P '{ node.name = fixture_pinned_recorder node.dont-move = true node.dont-fallback = true }' \
    - >/dev/null 2>"$scratch/capture-pinned.log" &
capture_pinned_pid=$!
await linked_to fixture_usb_mic fixture_recorder
await linked_to fixture_pinned_mic fixture_pinned_recorder
capture_id=$(node_id fixture_recorder)
wpctl set-volume "$capture_id" 0.37 2>>"$scratch/wpctl.log"

remove_node fixture_usb_mic
await source_is fixture_internal_mic
await linked_to fixture_internal_mic fixture_recorder
await linked_to fixture_pinned_mic fixture_pinned_recorder
add_source fixture_usb_mic 100
await source_is fixture_usb_mic
await linked_to fixture_usb_mic fixture_recorder
[[ $(node_id fixture_recorder) == "$capture_id" && $(stream_volume "$capture_id") == 'Volume: 0.37' ]]

# An ambiguous name cannot select the other microphone silently.
add_source fixture_usb_mic 150
await source_count fixture_usb_mic 2
await source_is fixture_internal_mic
await linked_to fixture_internal_mic fixture_recorder
remove_node fixture_usb_mic
await source_count fixture_usb_mic 1
await source_is fixture_usb_mic
await linked_to fixture_usb_mic fixture_recorder

wpctl set-default "$(node_id fixture_stock_mic)" 2>>"$scratch/wpctl.log"
await source_is fixture_stock_mic
await linked_to fixture_stock_mic fixture_recorder
remove_node fixture_stock_mic
await source_is fixture_usb_mic
await linked_to fixture_usb_mic fixture_recorder
add_source fixture_stock_mic 900
await source_is fixture_stock_mic
await linked_to fixture_stock_mic fixture_recorder
await linked_to fixture_pinned_mic fixture_pinned_recorder
[[ $(node_id fixture_recorder) == "$capture_id" && $(stream_volume "$capture_id") == 'Volume: 0.37' ]]

printf '%s\n' 'Isolated WirePlumber capture fallback, source-only matching, duplicate names, current default restore and pinned routing passed.'

node_serial() {
    pw-dump 2>/dev/null | jq -er --arg name "$1" \
        'first(.[] | select(.type == "PipeWire:Interface:Node" and .info.props["node.name"] == $name) | .info.props["object.serial"])'
}

stop_manager
cat > "$WIREPLUMBER_CONFIG_DIR/wireplumber.conf.d/98-fallback-list.conf" <<'CONF'
uke.playback-fallback = [ "fixture_returning_sink" "fixture_current_sink" ]
uke.playback-return = { delay-ms = 2000 }
CONF
add_sink fixture_current_sink 300
start_manager
await default_is fixture_current_sink
await linked_to fixture_stream fixture_current_sink
[[ $(node_id fixture_stream) == "$stream_id" ]]
wpctl set-volume "$stream_id" 0.41 2>>"$scratch/wpctl.log"

# Stock ranking favors the returning sink. A short-lived instance must not
# take over, and a new node with the same name needs its own full delay.
add_sink fixture_returning_sink 900
first_serial=$(node_serial fixture_returning_sink)
sleep 0.55
default_is fixture_current_sink
linked_to fixture_stream fixture_current_sink
remove_node fixture_returning_sink
sleep 0.15
add_sink fixture_returning_sink 900
[[ $(node_serial fixture_returning_sink) != "$first_serial" ]]
sleep 1.55
default_is fixture_current_sink
linked_to fixture_stream fixture_current_sink
await default_is fixture_returning_sink
await linked_to fixture_stream fixture_returning_sink
[[ $(node_id fixture_stream) == "$stream_id" && $(stream_volume "$stream_id") == 'Volume: 0.41' ]]
await linked_to fixture_pinned fixture_pinned_sink

# Fail over before a pending return delay when the current endpoint vanishes.
remove_node fixture_returning_sink
await default_is fixture_current_sink
add_sink fixture_returning_sink 900
sleep 0.15
default_is fixture_current_sink
remove_node fixture_current_sink
for ((attempt=0; attempt<10; attempt++)); do
    if default_is fixture_returning_sink; then break; fi
    sleep 0.05
done
default_is fixture_returning_sink
await linked_to fixture_stream fixture_returning_sink

# An explicit selection during the settling window supersedes the timer.
add_sink fixture_current_sink 300
remove_node fixture_returning_sink
await default_is fixture_current_sink
add_sink fixture_returning_sink 900
sleep 0.15
default_is fixture_current_sink
wpctl set-default "$(node_id fixture_pinned_sink)" 2>>"$scratch/wpctl.log"
await default_is fixture_pinned_sink
sleep 2.05
default_is fixture_pinned_sink
await linked_to fixture_stream fixture_pinned_sink
await linked_to fixture_pinned fixture_pinned_sink
[[ $(node_id fixture_stream) == "$stream_id" && $(stream_volume "$stream_id") == 'Volume: 0.41' ]]

printf '%s\n' 'Isolated WirePlumber playback return settling, fresh node identity, immediate failover and manual selection passed.'
