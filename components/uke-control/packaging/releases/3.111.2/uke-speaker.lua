-- SPDX-License-Identifier: MIT
-- PipeWire mixes the playback stream before it reaches the speaker EQ.
local linking = require ("linking-utils")
local utils = require ("common-utils")

-- Sound for the front only: mono, a centre channel or a full FL and FR pair.
-- A single FL or FR is a channel test, and any rear or side channel is already
-- placed by the application. Unpositioned channels carry no direction.
local front = { MONO = true, FC = true, FL = true, FR = true, LFE = true }

local function is_front_only (stream)
  local found = false
  for param in stream:iterate_params ("EnumFormat") do
    local f = param:parse ().properties
    if f.mediaSubtype ~= "raw" or not f.channels or not f.position then
      return false
    end
    local has = {}
    for i = 1, f.channels do
      local position = f.position[i]
      if not front[position] then return false end
      has[position] = true
    end
    if not (has.MONO or has.FC or has.FL) or has.FL ~= has.FR then return false end
    found = true
  end
  return found
end

local function mix_options (stream)
  local values = {}
  for param in stream:iterate_params ("Props") do
    local pairs = param:parse ().properties.params or {}
    for i = 1, #pairs - 1, 2 do
      values[pairs[i]] = pairs[i + 1]
    end
  end
  return values
end

local function set_method (stream, method)
  stream:set_param ("Props", Pod.Object {
    "Spa:Pod:Object:Param:Props", "Props",
    params = Pod.Struct { "channelmix.upmix-method", method }
  })
end

SimpleEventHook {
  name = "linking/uke-speaker",
  after = "linking/prepare-link",
  before = "linking/link-target",
  interests = { EventInterest { Constraint { "event.type", "=", "select-target" } } },
  execute = function (event)
    local _, _, si, props, flags, target = linking:unwrap_select_target_event (event)
    if not target or props["media.class"] ~= "Stream/Output/Audio" then return end
    local stream = si:get_associated_proxy ("node")
    local sink = target:get_associated_proxy ("node")
    if not stream then return end
    local p = sink and sink.properties or {}
    local speaker = p["api.alsa.path"] == "hw:POCOPadX1,1" and
        p["media.class"] == "Audio/Sink" and
        p["device.profile.name"] == "HiFi: Speaker: sink"
    if not speaker and not flags.uke_simple_mix then return end
    local mix = mix_options (stream)
    local method = mix["channelmix.upmix-method"]
    local enable = speaker and not flags.can_passthrough and
        not utils.parseBool (props["stream.dont-remix"]) and
        not utils.parseBool (props["node.exclusive"]) and
        mix["channelmix.disable"] == false and mix["channelmix.upmix"] == true and
        is_front_only (stream)
    if enable and method == "none" then
      set_method (stream, "simple")
      flags.uke_simple_mix = true
    elseif not enable and flags.uke_simple_mix then
      -- Leave application overrides intact on a move to headphones or DP.
      if method == "simple" then set_method (stream, "none") end
      flags.uke_simple_mix = nil
    end
  end,
}:register ()
