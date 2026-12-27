-- SPDX-License-Identifier: MIT
-- Passive, session-owned routing. No recording files, ADC writes or network I/O.
-- SPDX-License-Identifier: MIT
-- Pure control decisions; never called from an audio processing callback.
local M = {}
M.channels = { ["uke-amic1"] = "AUX0", ["uke-amic3"] = "AUX1",
               ["uke-amic4"] = "AUX2", ["uke-amic5"] = "AUX3" }
function M.qualified(p, positions)
  local marker = p["alsa.components"]
  local suffix = type(marker) == "string" and
    marker:match("^mic:uke%-4ch%-v4 kernel:%d+%.%d+%.%d+%-%d+(.*)$")
  local versioned = suffix == "" or suffix == "-unstable" or
    suffix == "-senemos" or suffix == "-senemos-development"
  return p["media.class"] == "Audio/Source" and p["device.api"] == "alsa"
    and (p["alsa.card_name"] == "POCO-Pad-X1" or p["alsa.long_card_name"] == "Xiaomi Pad 7")
    and versioned
    and tonumber(p["audio.channels"]) == 4 and type(positions) == "table"
    and #positions == 4 and positions[1] == "AUX0" and positions[2] == "AUX1"
    and positions[3] == "AUX2" and positions[4] == "AUX3"
end
function M.choose(selection, stream, qualified)
  if not qualified then return nil, "unqualified_array" end
  if stream.explicit_target then return nil, "explicit_target_preserved" end
  if stream.internal or stream.raw or stream.role == "Production"
    or (stream.channels ~= 1 and stream.channels ~= 2) then
    return nil, "raw_or_unknown_stream_preserved"
  end
  if M.channels[selection] then return selection, "manual" end
  if selection ~= "auto" then return nil, "invalid_preference" end
  -- shortcut: profiles remain uncalibrated; enable only after acoustic acceptance.
  return nil, "uncalibrated_auto_keeps_raw"
end
function M.speech(profile, selection, stream, qualified)
  if not qualified then return nil, "unqualified_array" end
  if stream.explicit_target or stream.internal or stream.raw or stream.dont_filter
      or stream.role == "Production" or (stream.channels ~= 1 and stream.channels ~= 2) then
    return nil, "explicit_or_raw_stream_preserved"
  end
  if profile ~= "calls" and profile ~= "all" then return nil, "processing_off_or_unknown" end
  if profile == "calls" and stream.role ~= "Communication" and stream.purpose ~= "call"
      and stream.purpose ~= "narration" then return nil, "non_speech_stream_preserved" end
  if M.channels[selection] then return selection, "speech_manual_channel" end
  if selection == "auto" then return "array", "adaptive_array" end
  return nil, "invalid_preference"
end
function M.context(p)
  local camera = p["uke.microphone.camera"]
  local purpose = p["uke.microphone.purpose"]
  if camera ~= "front" and camera ~= "rear" and camera ~= "none" then camera = "unknown" end
  if purpose ~= "call" and purpose ~= "scene" and purpose ~= "narration" and purpose ~= "recording" then
    purpose = p["media.role"] == "Communication" and "call" or "unknown"
  end
  return camera, purpose
end

local policy = M
local manual = Plugin.find("uke-microphone-policy")
local lutils = require("linking-utils")
local log = Log.open_topic("s-uke-microphone")
local modules = {}
local selection, processing, agc = "auto", "calls", false
local nodes = ObjectManager { Interest { type = "node" } }
local function yes(value) return value == true or value == "true" end
local function positions(p)
  if not p["audio.position"] then return nil end
  local ok, value = pcall(function() return Json.Raw(p["audio.position"]):parse() end)
  return ok and value or nil
end
local function qualified(p) return policy.qualified(p, positions(p)) end
local function array_node()
  local found
  for node in nodes:iterate() do
    if qualified(node.properties) then
      if found then return nil end
      found = node
    end
  end
  return found
end
local function source_node(key)
  for node in nodes:iterate() do
    if node.properties["uke.microphone.key"] == key and node.properties["uke.microphone.stage"] == "source" then return node end
  end
end
local function tag(p, key, path, id, stage, engine)
  p["uke.microphone.internal"] = true
  p["uke.microphone.key"] = key
  p["uke.microphone.path"] = path
  p["uke.microphone.id"] = id
  p["uke.microphone.stage"] = stage
  p["uke.microphone.processing"] = engine
  return p
end
local function make_path(array, key, id, speech)
  local serial = array.properties["object.serial"]
  local path = tostring(serial) .. ":" .. key
  local name = speech and ("uke.mic.speech." .. id .. (agc and ".agc-on" or ".agc-off")) or ("uke.mic.selected." .. id)
  local adaptive = id == "array"
  local camera = key == "front" or key == "rear"
  local ultrasound = key == "ultrasound"
  local beam = key == "beam"
  if camera then name = "uke.video." .. key .. "." .. array.properties["node.name"] end
  if ultrasound then name = "uke.ultrasound.rx" end
  if beam then name = "uke.mic.beam." .. serial end
  local engine = speech and "webrtc" or (beam and "beam" or "none")
  local capture = tag({
    ["node.name"] = name .. ".capture", ["target.object"] = adaptive and speech and ("uke.mic.beam." .. serial) or serial,
    ["audio.position"] = Json.Array(beam and {"AUX0","AUX1","AUX2","AUX3"} or {adaptive and "MONO" or policy.channels[id]}), ["audio.rate"] = 48000,
    ["stream.dont-remix"] = true, ["node.passive"] = true,
    ["node.dont-fallback"] = true, ["node.dont-reconnect"] = true,
  }, key, path, id, "capture", engine)
  local source = tag({
    ["node.name"] = name, ["media.class"] = "Audio/Source/Internal",
    ["audio.position"] = Json.Array {"MONO"},
    ["audio.rate"] = 48000, ["node.virtual"] = true, ["node.hidden"] = true,
    ["priority.session"] = 0, ["state.restore-props"] = false,
    ["node.description"] = speech and "Uke konuşma mikrofonu" or "Uke seçili mikrofon",
  }, key, path, id, "source", engine)
  if camera or ultrasound then
    source["media.class"] = "Audio/Source"
    source["node.hidden"] = false
    source["node.description"] = ultrasound and "Uke ADC3 passive RX (48 kHz)" or ("Uke video " .. key)
  end
  if beam then source["node.description"] = "Uke adaptive microphone array" end
  local library, args
  if beam or ultrasound then
    library = "libpipewire-module-filter-chain"
    local filter = beam and Json.Object {
      type="ladspa", name="array", plugin="libuke_array", label="uke_array"
    } or Json.Object {
      type="builtin", name="rx", label="bq_highpass",
      control=Json.Object { Freq=20000, Q=0.70710678 }
    }
    args = Json.Object {
      ["audio.rate"]=48000,
      ["filter.graph"]=Json.Object {nodes=Json.Array {filter}},
      ["capture.props"]=Json.Object(capture), ["playback.props"]=Json.Object(source),
    }
  elseif speech then
    source["uke.microphone.effects"] = agc and "aec,ns,hpf,agc" or "aec,ns,hpf"
    if adaptive then source["uke.microphone.effects"] = source["uke.microphone.effects"] .. ",beamforming,ambient" end
    local reference = tag({
      ["node.name"] = name .. ".reference", ["node.passive"] = true,
      ["stream.capture.sink"] = true, ["stream.monitor"] = true,
      ["audio.position"] = Json.Array {"FL","FR"}, ["audio.rate"] = 48000,
    }, key, path, id, "reference", "webrtc")
    library = "libpipewire-module-echo-cancel"
    args = Json.Object {
      ["library.name"] = "aec/libspa-aec-webrtc", ["monitor.mode"] = true,
      ["audio.position"] = Json.Array {"MONO"}, ["audio.rate"] = 48000,
      ["aec.args"] = Json.Object {
        ["webrtc.high_pass_filter"] = true, ["webrtc.noise_suppression"] = true,
        ["webrtc.gain_control"] = agc,
      },
      ["capture.props"] = Json.Object(capture), ["source.props"] = Json.Object(source),
      ["sink.props"] = Json.Object(reference),
    }
  else
    library = "libpipewire-module-loopback"
    args = Json.Object { ["audio.position"] = Json.Array {"MONO"},
      ["capture.props"] = Json.Object(capture), ["playback.props"] = Json.Object(source) }
  end
  local ok, module = pcall(LocalModule, library, args:get_data(), {})
  if ok and module then
    modules[key] = {module=module, serial=serial, name=name}
  else
    log:warning("Microphone path unavailable; preserving ordinary capture")
  end
end
local function speech_key(id) return "speech:" .. id .. (agc and ":agc-on" or ":agc-off") end
local function reconcile()
  selection = Settings.get_string("uke.microphone.selection") or "auto"
  processing = Settings.get_string("uke.microphone.processing") or "off"
  agc = Settings.get_boolean("uke.microphone.agc") or false
  local array, wanted = array_node(), {}
  if array then
    wanted.ultrasound = {id="uke-amic3"}
    local name = array.properties["node.name"] or ""
    if selection == "auto" and #name <= 180 and name:match("^alsa_input%.[%w_.:%-]+$") then
      wanted.front = {id="uke-amic3"}
      wanted.rear = {id="uke-amic4"}
    end
  end
  local speech_id = policy.channels[selection] and selection or (selection == "auto" and "array" or nil)
  if array and speech_id and (processing == "calls" or processing == "all") then
    if speech_id == "array" then wanted.beam = {id="array"} end
    wanted[speech_key(speech_id)] = {id=speech_id, speech=true}
  end
  for key, entry in pairs(modules) do
    local node = source_node(key)
    -- Preferences apply only to new streams. Existing recordings retain their path.
    if not array or entry.serial ~= array.properties["object.serial"] or
        (not wanted[key] and (not node or node:get_state() ~= "running")) then
      entry.module:unload(); modules[key] = nil
    end
  end
  if array then for key, request in pairs(wanted) do
    if not request.speech and not modules[key] then make_path(array, key, request.id, false) end
  end end
  if array and speech_id then
    local key = speech_key(speech_id)
    if wanted[key] and not modules[key] and (speech_id ~= "array" or source_node("beam")) then
      make_path(array, key, speech_id, true)
    end
  end
end
nodes:connect("object-added", function(_, node)
  if qualified(node.properties) then reconcile() end
  if node.properties["uke.microphone.stage"] == "source" then
    if node.properties["uke.microphone.key"] == "beam" then reconcile() end
    node:connect("state-changed", function() reconcile() end)
  end
end)
nodes:connect("object-removed", function(_, node)
  if qualified(node.properties) then reconcile() end
end)
for _, key in ipairs {"uke.microphone.selection", "uke.microphone.processing", "uke.microphone.agc"} do
  Settings.subscribe(key, reconcile)
end
nodes:activate()
SimpleEventHook {
  name = "linking/uke-microphone-selection",
  after = { "linking/get-filter-from-target" }, before = "linking/prepare-link",
  interests = { EventInterest { Constraint { "event.type", "=", "select-target" } } },
  execute = function(event)
    local _, om, si, props, flags, target = lutils:unwrap_select_target_event(event)
    if not target or props["media.class"] ~= "Stream/Input/Audio" then return end
    local node, physical = si:get_associated_proxy("node"), target:get_associated_proxy("node")
    if not node or not physical or array_node() ~= physical then return end
    if flags.peer_id then
      if not flags.has_defined_target and flags.uke_path == flags.peer_id then
        for peer in om:iterate {type="SiLinkable"} do
          if peer.id == flags.peer_id then event:set_data("target", peer) break end
        end
      end
      return
    end
    if flags.was_handled then return end
    local count = 0
    for port in node:iterate_ports() do if port:get_direction() == "input" then count=count+1 end end
    local p = node.properties
    if count == 0 then count = tonumber(p["audio.channels"]) or 0 end
    if count == 0 then
      for pod in node:iterate_params("EnumFormat") do
        local channels = tonumber(pod:parse().properties.channels)
        if not channels or (count > 0 and count ~= channels) then return end
        count = channels
      end
    end
    local _, purpose = policy.context(p)
    local stream = {channels=count, role=p["media.role"], purpose=purpose,
      explicit_target=flags.has_defined_target, internal=yes(p["uke.microphone.internal"]),
      raw=yes(p["uke.microphone.raw"]), dont_filter=yes(p["node.dont-filter"])}
    local chosen = policy.speech(processing, selection, stream, qualified(physical.properties))
    local key = chosen and speech_key(chosen) or nil
    local entry = key and modules[key] or nil
    local name
    if entry and entry.serial == physical.properties["object.serial"] then
      name = entry.name
    elseif manual and not stream.dont_filter then
      name = manual:call("replacement-target", node, physical, not not flags.has_defined_target)
    end
    if not name then return end
    local replacement = om:lookup {type="SiLinkable", Constraint {"node.name", "=", name}}
    if replacement and lutils.canLink(props, replacement) then flags.uke_path = replacement.id; event:set_data("target", replacement) end
  end,
}:register()
