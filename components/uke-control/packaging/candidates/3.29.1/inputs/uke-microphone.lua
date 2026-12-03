-- SPDX-License-Identifier: MIT
-- Access stock linking state maintained by WirePlumber's Lua linking hooks.
local policy = Plugin.find("uke-microphone-policy")
if not policy then return end
local lutils = require("linking-utils")

SimpleEventHook {
  name = "linking/uke-microphone-selection",
  after = { "linking/get-filter-from-target" },
  before = "linking/prepare-link",
  interests = { EventInterest { Constraint { "event.type", "=", "select-target" } } },
  execute = function(event)
    local _, om, si, props, flags, target = lutils:unwrap_select_target_event(event)
    if not target or flags.was_handled or flags.peer_id or props["media.class"] ~= "Stream/Input/Audio" then return end
    local stream = si:get_associated_proxy("node")
    local physical = target:get_associated_proxy("node")
    if not stream or not physical then return end
    local name = policy:call("replacement-target", stream, physical, not not flags.has_defined_target)
    if not name then return end
    local replacement = om:lookup { type = "SiLinkable", Constraint { "node.name", "=", name } }
    if replacement and lutils.canLink(props, replacement) then event:set_data("target", replacement) end
  end,
}:register()
