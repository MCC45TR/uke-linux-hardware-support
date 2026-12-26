# SPDX-License-Identifier: GPL-2.0-only
def positive: type == "number" and isfinite and . > 0;
def valid:
    .build_number == 13548 and .model_type == "qwen3 1.7B Q4_0" and
    .n_batch == 256 and .n_ubatch == 64 and .n_threads == 8 and .flash_attn == 1 and
    (if $backend == "cpu" then
        .devices == "none" and .n_gpu_layers == 0 and .no_op_offload == 1
     else
        $backend == "htp" and .devices == "HTP0" and .n_gpu_layers == 99 and .no_op_offload == 0
     end) and
    (.samples_ts | type == "array" and length == 3 and all(.[]; positive));
select(type == "array" and length == 2 and all(.[]; valid))
| sort_by(.n_gen)
| select(.[0].n_gen == 0 and .[1].n_prompt == 0)
| (.[0].samples_ts|sort|.[1]) as $pp
| (.[1].samples_ts|sort|.[1]) as $tg
| {backend:$backend, units:"median tokens/s"} + (
    if $ARGS.named.cost == true then
        select(.[0].n_prompt == 256 and .[1].n_gen == 64)
        | $ARGS.named as $t
        | select(($t.elapsed | positive) and
                 ([$t.user, $t.system] | all(.[]; type == "number" and isfinite and . >= 0)) and
                 ($t.user + $t.system | positive))
        | {pp256:$pp, tg64:$tg, elapsed_s:$t.elapsed, cpu_s:($t.user + $t.system)}
    else
        select(.[0].n_prompt == 128 and .[1].n_gen == 16)
        | {pp128:$pp, tg16:$tg}
    end)
