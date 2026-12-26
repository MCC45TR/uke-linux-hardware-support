#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-2.0-only
set -euo pipefail
usage() {
    echo "Usage: $0 cpu|opencl|htp cli|server [ARGS...]  or  $0 -- /absolute/program [ARGS...]" >&2
    exit 2
}
(( EUID != 0 && $# >= 2 )) || usage
case $1 in
    --) [[ $2 == /* ]] || usage; exec uke-htp "$@" ;;
    cpu|opencl|htp) backend=$1 ;;
    *) usage ;;
esac
case $2 in cli|server) mode=$2 ;; *) usage ;; esac
shift 2
rt=${UKE_LLAMA_DIR:-$HOME/npu-runtime/llama-b13548}
model=${UKE_MODEL:-$HOME/Models/Qwen3-1.7B-Q4_0.gguf}
[[ $rt == /* && $rt != *[:\;]* && -x $rt/bin/llama-$mode && -d $rt/lib ]] ||
    { echo "Prepare the Snapdragon runtime first." >&2; exit 1; }
[[ -f $model && -s $model && -r $model ]] ||
    { echo "Set UKE_MODEL to a readable local GGUF file." >&2; exit 1; }
if [[ $backend == htp ]]; then
    here=$(cd -- "$(dirname -- "$0")" && pwd -P)
    model=$(realpath -e -- "$model")
    exec "$here/exec-htp.sh" "$rt" "$mode" -m "$model" -t 8 -b 256 -ub 64 -fa on "$@"
fi
export LD_LIBRARY_PATH="$rt/lib"
unset ADSP_LIBRARY_PATH GGML_HEXAGON_FA_SELECT GGML_HEXAGON_MM_SELECT
if [[ $backend == cpu ]]; then
    opts=(--device none -ngl 0 --no-op-offload)
else
    devices=$("$rt/bin/llama-cli" --list-devices)
    device=$(awk '/^[[:space:]]*(GPUOpenCL|OpenCL[0-9]+):/ {sub(/:$/, "", $1); print $1; exit}' <<<"$devices")
    [[ -n $device ]] || { echo "No OpenCL device reported by llama.cpp." >&2; exit 1; }
    opts=(--device "$device" -ngl 99)
fi
exec "$rt/bin/llama-$mode" -m "$model" "${opts[@]}" "$@"
