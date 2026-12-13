-- SPDX-License-Identifier: MIT
-- Exercise the stock linking handoff. The isolated daemon tests Rust lifecycle.
local event_state, hook, target_call
local linkable, admitted = true, true
package.preload["linking-utils"] = function() return {
  unwrap_select_target_event = function() return table.unpack(event_state, 1, 6) end,
  canLink = function() return linkable end,
} end
function EventInterest(value) return value end
function Constraint(value) return value end
function SimpleEventHook(value)
  value.register = function() hook = value end
  return value
end
local raw, stream_node, replacement = {}, {}, {}
Plugin = { find = function(name)
  assert(name == "uke-microphone-policy")
  return { call = function(_, action, stream, physical, explicit)
    assert(action == "replacement-target")
    target_call = {stream, physical, explicit}
    if admitted and not explicit then return "uke.mic.selected.uke-amic4" end
  end }
end }
dofile(arg[2])
assert(hook and not target_call)
local target = { get_associated_proxy = function() return raw end }
local stream = { get_associated_proxy = function() return stream_node end }
local om = { lookup = function(_, interest)
  assert(interest[1][3] == "uke.mic.selected.uke-amic4")
  return replacement
end }
local event = { set_data = function(self, _, value) self.target = value end }
event_state = { false, om, stream, { ["media.class"]="Stream/Input/Audio" }, {}, target }
hook.execute(event)
assert(event.target == replacement and target_call[1] == stream_node and target_call[2] == raw and target_call[3] == false)
event.target = nil
event_state[5] = { has_defined_target=true }
hook.execute(event); assert(event.target == nil and target_call[3] == true)
target_call = nil
event_state[5] = { was_handled=true }
hook.execute(event); assert(event.target == nil and target_call == nil)
event_state[5] = { peer_id=81 }
hook.execute(event); assert(event.target == nil and target_call == nil)
event_state[5] = {}; linkable = false
hook.execute(event); assert(event.target == nil)
linkable = true; admitted = false
hook.execute(event); assert(event.target == nil)
print("Adapter keeps stock linking precedence and native target readback")
