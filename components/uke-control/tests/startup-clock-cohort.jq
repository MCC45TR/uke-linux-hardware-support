# Run with jq -f startup-clock-cohort.jq evidence.json, then test .accepted.
# candidate identifies the installed kernel, slot, Core NEVRA and signed binary
# digest. Each attempts[] entry joins the transition receipt and the clock
# report produced under both privileged and ordinary journal access.
def fingerprint:
    type == "string" and test("^[0-9a-f]{64}$");

def described:
    type == "string" and length > 0;

def clock_ok($candidate):
    . as $clock |
    $clock.kernel == $candidate.kernel and $clock.slot == $candidate.slot and
    $clock.nevra == $candidate.nevra and $clock.digest == $candidate.digest and
    $clock.access.privileged == true and $clock.access.ordinary == true and
    ($clock.evidence |
        (.first_us | type) == "number" and (.restored_us | type) == "number" and
        (.time_set_us | type) == "number" and .first_us >= 0 and
        .first_us <= .restored_us and .restored_us <= .time_set_us and
        (.counter_anchor_us == null or
            ((.counter_anchor_us | type) == "number" and
             .first_us <= .counter_anchor_us and .counter_anchor_us <= .restored_us)) and
        (.first_ntp_us == null or
            ((.first_ntp_us | type) == "number" and .time_set_us <= .first_ntp_us)));

def route:
    . as $attempt |
    ($attempt.transition.previous_journal // []) as $journal |
    ($attempt.controlled // {}) as $controlled |
    ($controlled.boot_before == $attempt.transition.previous_hash and
     $controlled.boot_after == $attempt.transition.boot_hash) as $paired |
    if any($journal[]; .route == "restart") and any($journal[]; .route == "poweroff") then
        "unknown"
    elif ($paired and $controlled.method == "poweroff" and
          $controlled.observed_off == true and $controlled.observed_power_on == true and
          all($journal[]; .route != "restart")) then
        "cold"
    elif all($journal[]; .route != "poweroff") and
         (any($journal[]; .route == "restart" and .strength == "terminal") or
          ($paired and $controlled.method == "reboot" and $controlled.observed_reboot == true)) then
        "warm"
    else
        "unknown"
    end;

def outcome($candidate):
    . as $attempt |
    .transition as $transition |
    if .failed == true then "failed"
    elif $transition.type != "verified_boot_transition" or
         $transition.state.kernel != $candidate.kernel or $transition.state.slot != $candidate.slot or
         ($transition.boot_hash | fingerprint | not) or ($transition.previous_hash | fingerprint | not) or
         $transition.boot_hash == $transition.previous_hash or .clock.boot_fingerprint != $transition.boot_hash or
         (.clock | clock_ok($candidate) | not) then "invalid"
    else $attempt | route
    end;

.candidate as $candidate |
if ($candidate.digest | fingerprint | not) or ($candidate.kernel | described | not) or
   ($candidate.nevra | described | not) or ($candidate.slot != "a" and $candidate.slot != "b") or
   (.attempts | type) != "array" then
    error("candidate kernel, slot, package, digest and an attempts array are required")
else
    .attempts | to_entries | map({
        index: .key, boot_hash: .value.transition.boot_hash, result: (.value | outcome($candidate))
    })
end |
. as $results |
($results | map(select(.boot_hash | fingerprint)) | group_by(.boot_hash) |
    map(select(length > 1) | map(.index)) | add // []) as $duplicates |
($results | map(.index as $index | if $duplicates | index($index) then .result = "duplicate" else . end)) |
map(del(.boot_hash)) |
( group_by(.result) | map({key: .[0].result, value: length}) | from_entries ) as $counts |
($counts.cold // 0) as $cold |
($counts.warm // 0) as $warm |
{
    attempts: length, cold: $cold, warm: $warm,
    accepted: ($cold > 0 and $warm > 0 and $cold + $warm >= 30 and $cold + $warm == length),
    unaccepted: map(select(.result != "cold" and .result != "warm"))
}
