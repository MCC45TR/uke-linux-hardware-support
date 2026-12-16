# Apply the current ukectl contract to the pinned Rust client. Preserve all
# unrelated controls, command templates and confirmation requirements.
def switch: .id == "channel.set" or .id == "channel.preview";
if ([.catalog.actions[] | select(switch) | .id] | sort) != ["channel.preview","channel.set"]
    or any(.catalog.actions[] | select(switch); (.parameters | map(.id)) != ["channel"])
    or ($parameter[0].choices | map(.value)) != ["stable","dev"]
    or $parameter[0].default != "stable"
then error("Unexpected update channel contract") else
    (.catalog.actions[] | select(switch) | .parameters[0]) = $parameter[0]
end
