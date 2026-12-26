#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-2.0-only
# Sequential Qwen3 checks. No downloads or changes to system policy.
set -euo pipefail
umask 077
export LC_ALL=C
die() { echo "$*" >&2; exit 1; }
usage="Usage (desktop user): $0 [--accuracy|[--cpu-only] [--cost]]"
(( EUID )) || die "$usage"
backends=(cpu htp)
cost=false
case "$#:${1-}:${2-}" in
    0::|1:--accuracy:) ;;
    1:--cpu-only:) backends=(cpu) ;;
    1:--cost:) cost=true ;;
    2:--cpu-only:--cost) backends=(cpu); cost=true ;;
    *) die "$usage" ;;
esac
here=$(cd -- "$(dirname -- "$0")" && pwd -P)
rt=${UKE_LLAMA_DIR:-$HOME/npu-runtime/llama-b13548}
model=${UKE_MODEL:-$HOME/Models/Qwen3-1.7B-Q4_0.gguf}
[[ $rt == /* && $rt != *[:\;]* && -d $rt/lib && -x $rt/bin/llama-completion &&
   -x $rt/bin/llama-bench && $model == /* && -f $model && -r $model ]] || die "Prepare the runtime and reference model first."
command -v jq >/dev/null || die "Missing jq."
"$here/prepare-model.sh" --verify
work=$(mktemp -d -- "${TMPDIR:-/tmp}/uke-compare.XXXXXXXX")
work=$(realpath -e "$work")
trap 'rm -rf -- "$work"' EXIT
# Avoid external model, device, backend and profiling overrides.
for key in "${!GGML_@}" "${!LLAMA_ARG_@}"; do unset "$key"; done
unset ADSP_LIBRARY_PATH
common=(-m "$model" -t 8 -b 256 -ub 64 -fa on)
invoke() {
    local tool=$1 profile=$2
    shift 2
    local -a cmd=("$rt/bin/llama-$tool" "${common[@]}") envs=("LD_LIBRARY_PATH=$rt/lib")
    if [[ $backend == htp ]]; then
        envs=()
        if (( profile )); then envs+=(GGML_HEXAGON_PROFILE=1); fi
        cmd=("$here/exec-htp.sh" "$rt" "$tool" "${common[@]}")
    else
        cmd+=(--device none -ngl 0 --no-op-offload)
        if [[ $tool == bench ]]; then cmd+=(1); fi
    fi
    # Bound a verbose profile to 64 MiB per file and disable core dumps.
    local TIMEFORMAT="%3R %3U %3S"
    if ! (ulimit -c 0 && ulimit -f 65536 && {
        time timeout -k 5 180 env "${envs[@]}" "${cmd[@]}" "$@" >"$work/out" 2>"$work/log"
    } 2>"$work/time"); then
        tail -n 8 "$work/log" >&2
        die "$backend $tool failed."
    fi
    if ! awk -v backend="$backend" -v profile="$profile" -f "$here/check-run.awk" "$work/log"; then
        grep -Ei 'new session|offloaded .* layers|ggml-hex: .*(failed|error|defaulting)' "$work/log" | tail -8 >&2 || :
        die "$backend $tool lacks consistent execution evidence."
    fi
}
if [[ ${1:-} == --accuracy ]]; then
    [[ -x $rt/bin/llama-perplexity ]] || die "Missing llama-perplexity."
    (( $(df -B1 --output=avail "$work" | tail -1) > 268435456 )) || die "Insufficient temporary space."
    for n in 1 2 3 4; do
        printf 'At station %s the camera captured a sequence of frames. Two green squares moved slowly to the left. A lamp in the upper corner remained still. The sensor reported a stable temperature.\n' "$n"
        printf 'Örnek %s. Tablet önce boşta bekledi. Bir fotoğraf işlendi ve renkler aynı ayarlarla karşılaştırıldı. Kamera kapatıldıktan sonra ölçüm tekrarlandı.\n' "$n"
    done > "$work/text"
    common=(-m "$model" -t 8 -b 128 -ub 64 -fa on -c 128 --chunks 2 -f "$work/text"
            --kl-divergence-base "$work/base" --fit off -lv 4)
    backend=cpu
    invoke perplexity 0
    [[ $(stat -c %s "$work/base") == 38289924 ]] || die "Unexpected CPU logits file."
    backend=htp
    invoke perplexity 0 --kl-divergence
    awk '
        /^Mean +KLD: +[0-9]+[.][0-9]+ / {print; k++; divergence=$3}
        /^Same top p: +[0-9]+[.][0-9]+ / {print; p++; agreement=$4}
        END {if(k!=1 || p!=1 || agreement>100 || agreement<95 || divergence>0.025) exit 1}
    ' "$work/log" "$work/out" || die "Missing or divergent reference distribution."
    exit 0
fi
answer() {
    local prompt result
    printf -v prompt '<|im_start|>user\n%s /no_think<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n%s' "$1" "$2"
    invoke completion "$profile" --no-conversation --no-display-prompt --simple-io --no-warmup --fit off \
        --temp 0 -c 512 -n 8 -lv 5 -p "$prompt"
    result=$(<"$work/out")
    [[ $result == "$3 [end of text]" ]] || die "$backend failed reference question $4."
    printf '%s question %s matched %s\n' "$backend" "$4" "$3"
}
pp=128
tg=16
if $cost; then pp=256; tg=64; fi
for backend in "${backends[@]}"; do
    profile=0
    if [[ $backend == htp ]]; then profile=1; fi
    answer 'Name the capital of France. Answer in one word.' '' Paris 1
    answer 'What is 13 plus 29?' '13 + 29 = ' '42.' 2
    invoke bench 0 -p "$pp" -n "$tg" -r 3 -o json -v
    read -r elapsed user system <"$work/time"
    jq -e --arg backend "$backend" --argjson cost "$cost" \
        --argjson elapsed "$elapsed" --argjson user "$user" --argjson system "$system" \
        -f "$here/check-bench.jq" "$work/out" >"$work/$backend.json" ||
        die "Unexpected $backend benchmark configuration or samples."
    cat "$work/$backend.json"
done
if [[ -s $work/htp.json ]]; then
    jq -s --argjson cost "$cost" '
        if $cost then
            {prefill_ratio:(.[1].pp256 / .[0].pp256), decode_ratio:(.[1].tg64 / .[0].tg64),
             wall_ratio:(.[0].elapsed_s / .[1].elapsed_s),
             cpu_time_saved_pct:(100 * (1 - .[1].cpu_s / .[0].cpu_s))}
        else
            {prefill_ratio:(.[1].pp128 / .[0].pp128), decode_ratio:(.[1].tg16 / .[0].tg16)}
        end' "$work/cpu.json" "$work/htp.json"
fi
