#!/usr/bin/env bash
# A session, full layer offload and a basic answer are separate checks.
set -euo pipefail
case "${1:-}" in
    '') compare=0 ;;
    --compare-cpu) compare=1 ;;
    *) echo "Usage: $0 [--compare-cpu]" >&2; exit 2 ;;
esac
(( $# <= 1 )) || exit 2
here=$(cd -- "$(dirname -- "$0")" && pwd -P)
work=$(mktemp -d)
trap 'find "$work" -depth -delete' EXIT
prompt=(-lv 4 --fit off -c 512 --single-turn --simple-io --no-display-prompt --temp 0 -n 32
        -p 'Name the capital of France. Answer in one word. /no_think')
run() {
    local label=$1
    shift
    if ! timeout -k 5s 180s "$@" "${prompt[@]}" >"$work/$label.answer" 2>"$work/$label.log"; then
        tail -n 12 "$work/$label.log" >&2
        exit 1
    fi
    # Only accept a standalone answer, never a mention in an explanation.
    grep -Eixq '[[:space:]]*Paris[.!]?[[:space:]]*' "$work/$label.answer" ||
        { echo "Expected a one-word answer from $label." >&2; exit 1; }
}
if [[ ${UKE_HTP_MANAGED:-0} == 1 ]]; then
    run htp "$here/run-local.sh" htp cli
else
    run htp "$here/qwen-htp.sh" cli
fi
if grep -Eq "FastRPC capability query failed|failed to query HTP version" "$work/htp.log"; then
    echo "HTP capability detection failed." >&2
    exit 1
fi
grep -Eq 'ggml-hex: HTP0 new session : ' "$work/htp.log" ||
    { echo "Missing HTP0 session evidence." >&2; exit 1; }
awk '/offloaded .* layers to GPU/ {
        n++
        if ($0 !~ /offloaded [1-9][0-9]*\/[1-9][0-9]* layers to GPU/) exit 1
        sub(/^.*offloaded /, ""); split($1, a, "/")
        if (a[1] != a[2]) exit 1
     }
     END { if (n != 1) exit 1 }' "$work/htp.log" ||
    { echo "Expected one full layer offload report." >&2; exit 1; }
echo "HTP0 session, layer offload and sample answer confirmed."
if (( compare )); then
    rt=${UKE_LLAMA_DIR:-$HOME/npu-runtime/llama-b13548}
    model=${UKE_MODEL:-$HOME/Models/Qwen3-1.7B-Q4_0.gguf}
    run cpu env -u ADSP_LIBRARY_PATH -u GGML_HEXAGON_FA_SELECT -u GGML_HEXAGON_MM_SELECT \
        LD_LIBRARY_PATH="$rt/lib" "$rt/bin/llama-cli" -m "$model" \
        --device none -ngl 0 --no-op-offload -t 8 -b 256 -ub 64 -fa on
    if grep -Eq 'ggml-hex: HTP[0-9]+ new session|offloaded [1-9][0-9]*/' "$work/cpu.log"; then
        echo "Unexpected offload during the CPU reference." >&2
        exit 1
    fi
    echo "Both runs returned the expected one-word answer."
fi
