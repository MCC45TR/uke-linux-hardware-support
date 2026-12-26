#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-2.0-only
# Run only the user process from the managed, root-owned shell directory.
# FastRPC 1.0.10 uses the working directory for shell discovery on Fedora.
set -euo pipefail
(( EUID != 0 && $# >= 2 )) || exit 2
rt=$1
shift
case $1 in cli|server|completion|bench|mtmd-cli|perplexity) tool=$1 ;; *) exit 2 ;; esac
shift
case ${UKE_HTP_MATH:-auto} in
    auto) mm=3 ;;
    hvx) mm=1 ;;
    *) echo "Use UKE_HTP_MATH=auto or hvx." >&2; exit 2 ;;
esac
[[ $rt == /* && $rt != *[:\;]* && -x $rt/bin/llama-$tool && -f $rt/lib/libggml-htp-v73.so ]] ||
    { echo "Missing Snapdragon runtime or v73 backend." >&2; exit 1; }
unset DSP_LIBRARY_PATH
export ADSP_LIBRARY_PATH="$rt/lib"
exec uke-htp -- /usr/bin/env -C /run/uke-htp/cdsp "LD_LIBRARY_PATH=$rt/lib" \
    GGML_HEXAGON_FA_SELECT=1 GGML_HEXAGON_MM_SELECT="$mm" \
    "$rt/bin/llama-$tool" --device HTP0 -ngl 99 "$@"
