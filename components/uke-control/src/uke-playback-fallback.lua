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

local function register_fallback (direction, node_type, capture_eligible)
  local key = "uke." .. direction .. "-fallback"
  local ranks = configured_ranks (key)
  if not ranks then return end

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
      if event:get_data ("selected-node") then return end
      local candidates = event:get_data ("available-nodes")
      if not candidates then return end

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
        if (not capture_eligible or (not ambiguous[name] and capture_eligible (node)))
            and (not rank or candidate_rank < rank) then
          preferred, rank = name, candidate_rank
        end
      end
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
