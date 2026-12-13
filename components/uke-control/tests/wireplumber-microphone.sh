#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -Eeuo pipefail
export LC_ALL=C

[[ $# == 2 ]]
module=$(realpath -e -- "$1")
system_modules=$(realpath -e -- "$2")
work=$(mktemp -d)
server_pid=
policy_pid=
cleanup() {
    for pid in "$policy_pid" "$server_pid"; do
        if [[ -n $pid ]]; then
            kill "$pid" 2>/dev/null || :
            wait "$pid" 2>/dev/null || :
        fi
    done
    find "$work" -depth -delete
}
trap cleanup EXIT

install -d -m700 "$work/runtime" "$work/modules" "$work/state" "$work/config/pipewire/pipewire.conf.d"
ln -s -- "$module" "$work/modules/libwireplumber-module-uke-microphone-policy.so"
export XDG_RUNTIME_DIR="$work/runtime"
export XDG_CONFIG_HOME="$work/config"
export PIPEWIRE_RUNTIME_DIR="$work/runtime"
export WIREPLUMBER_MODULE_DIR="$work/modules:$system_modules"
export WIREPLUMBER_CONFIG_DIR="$work"
export WIREPLUMBER_STATE_DIR="$work/state"
unset PIPEWIRE_REMOTE

# Only synthetic, silent nodes exist in this private PipeWire graph.
cat > "$XDG_CONFIG_HOME/pipewire/pipewire.conf.d/10-uke-test-nodes.conf" <<'PIPEWIRE'
context.objects = [
  { factory = adapter args = {
    factory.name = support.null-audio-sink
    node.name = uke-fitted-array-fixture
    media.class = Audio/Source
    device.api = alsa
    alsa.card_name = POCO-Pad-X1
    alsa.components = "mic:uke-4ch-v4 kernel:7.3.7-6"
    audio.channels = 4
    audio.position = [ AUX0 AUX1 AUX2 AUX3 ]
    object.linger = true
  } }
  { factory = adapter args = {
    factory.name = support.null-audio-sink
    node.name = uke-unrelated-source-fixture
    media.class = Audio/Source
    audio.position = [ MONO ]
    object.linger = true
  } }
]
PIPEWIRE

cat > "$work/fixture.conf" <<EOF
context.spa-libs = { support.* = support/libspa-support }
context.modules = [
  { name = libpipewire-module-protocol-native }
  { name = libpipewire-module-metadata }
]
wireplumber.settings.schema = {
  uke.microphone.selection = {
    name = "Fixture selection"
    description = "Select a passive test path"
    type = "string"
    default = "auto"
  }
}
wireplumber.profiles = { fixture = { tests.uke-microphone = required } }
wireplumber.components = [
  { name = libwireplumber-module-lua-scripting, type = module,
    provides = support.lua-scripting }
  { name = client-context, type = built-in, provides = support.client-context,
    arguments = { context.modules = [
      { name = libpipewire-module-protocol-native }
      { name = libpipewire-module-client-node }
      { name = libpipewire-module-adapter }
      { name = libpipewire-module-spa-node-factory }
      { name = libpipewire-module-metadata }
    ] } }
  { name = libwireplumber-module-settings, type = module,
    arguments = { metadata.name = sm-settings }, provides = metadata.sm-settings }
  { name = settings-instance, type = built-in,
    arguments = { metadata.name = sm-settings }, provides = support.settings,
    requires = [ metadata.sm-settings ] }
  { name = libwireplumber-module-uke-microphone-policy, type = module,
    provides = support.uke-microphone-policy, requires = [ support.client-context support.settings ] }
  { name = "$work/fixture.lua", type = script/lua,
    provides = tests.uke-microphone,
    requires = [ support.lua-scripting support.client-context support.uke-microphone-policy ] }
]
EOF

cat > "$work/fixture.lua" <<'LUA'
local module = assert(Plugin.find("uke-microphone-policy"))
local nodes = ObjectManager { Interest { type = "node" } }
local loopback = "uke.mic.selected.uke-amic4"
local setting = "uke.microphone.selection"
local function find(name)
  return nodes:lookup { type = "node", Constraint { "node.name", "=", name } }
end
local fitted, unrelated
local made, removed = 0, 0
nodes:connect("installed", function()
  fitted = assert(find("uke-fitted-array-fixture"))
  unrelated = assert(find("uke-unrelated-source-fixture"))
  assert(Settings.get_string(setting) == "auto")
  assert(not find(loopback))
  assert(not module:call("replacement-target", unrelated, fitted, false))
  assert(Settings.set(setting, Json.String("uke-amic4")))
end)
nodes:connect("object-added", function(_, node)
  if node.properties["node.name"] ~= loopback then return end
  assert(fitted and unrelated)
  made = made + 1
  assert(not module:call("replacement-target", unrelated, fitted, true))
  assert(not module:call("replacement-target", unrelated, unrelated, false))
  assert(Settings.set(setting, Json.String("auto")))
end)
nodes:connect("object-removed", function(_, node)
  if node.properties["node.name"] ~= loopback then return end
  removed = removed + 1
  assert(removed == made)
  if removed == 1 then
    assert(Settings.set(setting, Json.String("uke-amic4")))
  elseif removed == 2 then
    Log.open_topic("s-uke-microphone-test"):warning("UKE_MICROPHONE_NATIVE_EVENTS_OK")
  end
end)
nodes:activate()
LUA

pipewire > "$work/pipewire.log" 2>&1 &
server_pid=$!
for attempt in {1..40}; do
    [[ ! -S $XDG_RUNTIME_DIR/pipewire-0 ]] || break
    kill -0 "$server_pid" || break
    sleep 0.1
done
if [[ ! -S $XDG_RUNTIME_DIR/pipewire-0 ]]; then
    tail -n 30 "$work/pipewire.log" >&2
    exit 1
fi

wireplumber --config-file=fixture.conf --profile=fixture > "$work/wireplumber.log" 2>&1 &
policy_pid=$!
for attempt in {1..60}; do
    if grep -Fq UKE_MICROPHONE_NATIVE_EVENTS_OK "$work/wireplumber.log"; then
        echo 'WirePlumber delivered native Settings and graph events for two passive microphone paths'
        exit 0
    fi
    kill -0 "$policy_pid" 2>/dev/null || break
    sleep 0.1
done
tail -n 80 "$work/wireplumber.log" >&2
exit 1
