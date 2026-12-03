-- SPDX-License-Identifier: MIT

local log = Log.open_topic ("s-uke-playback-fallback")

local function configured_ranks (key)
  local order = Conf.get_section_as_json (key, Json.Array {})
  if not order or not order:is_array () then
    log:warning (key .. " must be an array of node names")
    return nil
  end

  local ranks = {}
  for index, name in ipairs (order:parse ()) do
    if type (name) ~= "string" or name == "" then
      log:warning (key .. " contains an invalid node name")
      return nil
    end
    ranks[name] = ranks[name] or index
  end
  if next (ranks) then
    return ranks
  end
end

local function playback_return_delay ()
  local config = Conf.get_section_as_json ("uke.playback-return", Json.Object {})
  local delay = config and config:is_object () and config:parse ()["delay-ms"]
  if delay == nil or delay == 0 then return nil end
  if type (delay) == "number" and math.tointeger (delay) and delay > 0 and delay <= 5000 then
    return delay
  end
  log:warning ("uke.playback-return requires an integer delay-ms from 0 to 5000")
end

local function current_playback (source)
  local om = source:call ("get-object-manager", "metadata")
  local metadata = om:lookup { Constraint { "metadata.name", "=", "default" } }
  local value = metadata and metadata:find (0, "default.audio.sink")
  local json = value and Json.Raw (value)
  if json and json:is_object () then
    return json:parse ().name
  end
end

local function guard_playback_return (delay)
  local pending, timer
  local function reset ()
    if timer then timer:destroy () end
    pending, timer = nil, nil
  end

  return function (event, nodes, ambiguous, preferred)
    local source = event:get_source ()
    local current = current_playback (source)
    local current_node = nodes[current]
    -- A missing fallback releases the route immediately.
    if not preferred or current == preferred or not current_node or ambiguous[current] then
      reset ()
      return preferred
    end
    local serial = nodes[preferred]["object.serial"]
    local current_serial = current_node["object.serial"]
    if not serial or not current_serial then
      reset ()
      return current
    end
    if not pending or pending.name ~= preferred or pending.serial ~= serial
        or pending.current_serial ~= current_serial then
      reset ()
      local candidate = { name = preferred, serial = serial, current_serial = current_serial }
      pending = candidate
      timer = Core.timeout_add (delay, function ()
        timer = nil
        candidate.settled = true
        source:call ("schedule-rescan", "default-nodes")
        return false
      end)
    end
    -- The stock rescan must still see the same eligible node after the delay.
    return pending.settled and preferred or current
  end, reset
end

local function register_fallback (direction, node_type, capture_eligible)
  local key = "uke." .. direction .. "-fallback"
  local ranks = configured_ranks (key)
  if not ranks then return end

  local settle, cancel
  if direction == "playback" then
    local delay = playback_return_delay ()
    if delay then settle, cancel = guard_playback_return (delay) end
  end
  local hook = "uke/" .. direction .. "-fallback"
  local result_key = key .. "-node"
  local function default_event ()
    return EventInterest {
      Constraint { "event.type", "=", "select-default-node" },
      Constraint { "default-node.type", "=", node_type },
    }
  end

  SimpleEventHook {
    name = hook .. "-find",
    after = { "default-nodes/find-selected-default-node", "default-nodes/find-stored-default-node" },
    before = { "default-nodes/find-best-default-node" },
    interests = { default_event () },
    execute = function (event)
      -- Stock manual selection and persisted history take precedence.
      if event:get_data ("selected-node") then
        if cancel then cancel () end
        return
      end
      local candidates = event:get_data ("available-nodes")
      if not candidates then
        if cancel then cancel () end
        return
      end

      local nodes, ambiguous = {}, {}
      for _, node in ipairs (candidates:parse ()) do
        local name = node["node.name"]
        if ranks[name] then
          if nodes[name] then ambiguous[name] = true end
          nodes[name] = node
        end
      end
      local preferred, rank
      for name, node in pairs (nodes) do
        local candidate_rank = ranks[name]
        if (not (capture_eligible or settle) or not ambiguous[name])
            and (not capture_eligible or capture_eligible (node))
            and (not rank or candidate_rank < rank) then
          preferred, rank = name, candidate_rank
        end
      end
      if settle then preferred = settle (event, nodes, ambiguous, preferred) end
      if preferred then event:set_data (result_key, preferred) end
    end,
  }:register ()

  -- Apply the opt-in choice after stock automatic ranking.
  SimpleEventHook {
    name = hook .. "-apply",
    after = { hook .. "-find", "default-nodes/find-best-default-node" },
    before = { "default-nodes/apply-default-node" },
    interests = { default_event () },
    execute = function (event)
      local preferred = event:get_data (result_key)
      if preferred then event:set_data ("selected-node", preferred) end
    end,
  }:register ()
end

local function microphone (node)
  local media_class = node["media.class"]
  if media_class ~= "Audio/Source" and media_class ~= "Audio/Source/Virtual" and media_class ~= "Audio/Duplex" then
    return false
  end
  local group = node["node.link-group"]
  return group == nil or not require ("filter-utils").is_filter_smart ("output", group)
end

register_fallback ("playback", "audio.sink")
register_fallback ("capture", "audio.source", microphone)
