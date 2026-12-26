#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-2.0-only
# Read the first text label of a single-line image with Granite Docling. No network or uploads.
set -euo pipefail
export LC_ALL=C UKE_HTP_MATH=hvx
umask 077
ulimit -c 0
die() { echo "$*" >&2; exit 1; }
(( EUID && $# == 2 )) && [[ $1 == cpu || $1 == htp ]] || die "Usage: $0 cpu|htp IMAGE"
here=$(cd -- "$(dirname -- "$0")" && pwd -P)
rt=${UKE_LLAMA_DIR:-$HOME/npu-runtime/llama-b13548}
dir=${UKE_OCR_DIR:-$HOME/Models}
file=granite-docling-258M-Q8_0.gguf
[[ $rt == /* && $rt != *[:\;]* && -x $rt/bin/llama-mtmd-cli ]] || die "Prepare the Snapdragon runtime first."
image=$(realpath -e -- "$2")
[[ -f $image && -r $image && -s $image ]] || die "Expected a readable local image."
"$here/prepare-model.sh" --ocr --verify >&2
for key in "${!LLAMA_ARG_@}"; do unset "$key"; done
opts=(-m "$dir/$file" --mmproj "$dir/mmproj-$file" --image "$image" -p 'Convert this page to docling.'
      --fit off --temp 0 -n 48 --image-max-tokens 128 --no-warmup -c 1024 -t 6 -b 256 -ub 64 -fa on)
if [[ ${GGML_HEXAGON_PROFILE:-0} == 1 ]]; then opts+=(-lv 5); fi
# This small model can repeat its heading. Return only the first complete
# text element. Do not concatenate repeated lines or emit partial markup.
if [[ $1 == cpu ]]; then
    unset ADSP_LIBRARY_PATH DSP_LIBRARY_PATH
    export LD_LIBRARY_PATH="$rt/lib"
    cmd=("$rt/bin/llama-mtmd-cli" --device none -ngl 0 --no-op-offload)
else
    cmd=("$here/exec-htp.sh" "$rt" mtmd-cli)
fi
timeout -k 5 90 "${cmd[@]}" --no-mmproj-offload "${opts[@]}" |
    awk '
        !seen && /<(text|section_header_level_[0-9]+)>/ {
            seen=1
            sub(/^.*<(text|section_header_level_[0-9]+)>/, "")
            if (!sub(/^(<loc_[0-9]+>){4}/, "")) next
            if (!sub(/<\/(text|section_header_level_[0-9]+)>.*/, "")) next
            if (length && !/[<>[:cntrl:]]/) result=$0
        }
        END {if (!length(result)) exit 1; print result}
    '
