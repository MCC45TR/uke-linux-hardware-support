#!/usr/bin/env bash
# Host-only tests. Substitute the hardware preflight and llama executables.
set -euo pipefail
cd -- "$(dirname -- "$0")"
work=$(mktemp -d)
trap 'find "$work" -depth -delete' EXIT
export HOME=$work UKE_LLAMA_DIR="$work/runtime dir" UKE_MODEL="$work/model file.gguf"
mkdir -p "$UKE_LLAMA_DIR"/{bin,lib}
printf GGUF > "$UKE_MODEL"
cp qwen-htp.sh htp-smoke-test.sh "$work/"
cat > "$work/check-htp.sh" <<'STUB'
#!/usr/bin/env bash
exit "${CHECK_RC:-0}"
STUB
cat > "$UKE_LLAMA_DIR/bin/llama-cli" <<'STUB'
#!/usr/bin/env bash
set -eu
if [[ ${3:-} == --device && ${4:-} == none ]]; then
    [[ $1 == -m && $2 == "$UKE_MODEL" && $5 == -ngl && $6 == 0 && $7 == --no-op-offload ]]
    [[ -z ${ADSP_LIBRARY_PATH:-} && $LD_LIBRARY_PATH == "$UKE_LLAMA_DIR/lib" ]]
    if [[ $CASE == cpu_leak ]]; then echo "offloaded 1/29 layers to GPU" >&2; fi
    if [[ $CASE == cpu_wrong ]]; then echo Lyon; else echo Paris; fi
    exit 0
fi
[[ $GGML_HEXAGON_FA_SELECT == 1 && $GGML_HEXAGON_MM_SELECT == 3 ]]
[[ $ADSP_LIBRARY_PATH == "/usr/lib/dsp/cdsp;$UKE_LLAMA_DIR/lib" ]]
[[ $1 == -m && $2 == "$UKE_MODEL" ]]
shift 2
[[ $* == "--device HTP0 -ngl 99 -t 8 -b 256 -ub 64 -fa on"* ]]
case $CASE in
    fallback) echo "ggml-hex: failed to query HTP version (err 114) defaulting to v73" >&2; echo "ggml-hex: HTP0 new session : session-id 1 domain-id 3" >&2 ;;
    mixed) echo "load_tensors: offloaded 1/29 layers to GPU" >&2; echo "ggml-hex: HTP0 new session : session-id 1 domain-id 3" >&2 ;;
    negated) echo "Not Paris"; exit 0 ;;
    cpu) echo Paris; exit 0 ;;
    missing) ;;
    *) echo "ggml-hex: HTP0 new session : session-id 1 domain-id 3" >&2 ;;
esac
echo "load_tensors: offloaded ${LAYERS:-29/29} layers to GPU" >&2
if [[ $CASE == wrong ]]; then echo Rome; else echo Paris; fi
exit "${RUN_RC:-0}"
STUB
chmod +x "$work/check-htp.sh" "$UKE_LLAMA_DIR/bin/llama-cli"
ln -s llama-cli "$UKE_LLAMA_DIR/bin/llama-server"
export CASE=good GGML_HEXAGON_MM_SELECT=2
run="$work/htp-smoke-test.sh"
reject() {
    if "$@" >/dev/null 2>&1; then echo "Unexpected success: $*" >&2; exit 1; fi
}
"$run"
"$run" --compare-cpu
reject env CASE=cpu_wrong "$run" --compare-cpu
reject env CASE=cpu_leak "$run" --compare-cpu
reject env CASE=mixed "$run"
reject env CASE=negated "$run"
reject "$run" --unknown
"$work/qwen-htp.sh" server --port 8181 >/dev/null
reject env CASE=cpu "$run"
reject env CASE=missing "$run"
reject env CASE=wrong "$run"
reject env LAYERS=1/29 "$run"
reject env LAYERS=0/0 "$run"
reject env RUN_RC=1 "$run"
reject env CHECK_RC=1 "$run"
reject "$work/qwen-htp.sh" invalid
reject env CASE=fallback "$run"
cp run-local.sh "$work/"
cat > "$work/uke-htp" <<'STUB'
#!/usr/bin/env bash
set -eu
if [[ $1 == -- ]]; then shift; exec "$@"; fi
exec "$HOME/qwen-htp.sh" "$@"
STUB
chmod +x "$work/uke-htp"
export PATH="$work:$PATH" UKE_HTP_MANAGED=1
"$run" --compare-cpu
reject env CASE=fallback "$run"
"$work/run-local.sh" -- /usr/bin/test "two words" = "two words"
reject "$work/run-local.sh" -- relative
"$work/run-local.sh" cpu cli | grep -Fxq Paris
reject "$work/run-local.sh" opencl cli
reject env UKE_LLAMA_DIR="$work/bad" ./prepare-llama.sh "$UKE_MODEL"
[[ ! -e $work/bad ]]
cat > "$UKE_LLAMA_DIR/bin/llama-cli" <<'STUB'
#!/usr/bin/env bash
set -eu
if [[ $1 == --list-devices ]]; then
    printf 'Available devices:\n  HTP0: Hexagon\n  GPUOpenCL: Adreno\n'
    exit
fi
[[ $1 == -m && $2 == "$UKE_MODEL" && $3 == --device && $4 == GPUOpenCL ]]
[[ $5 == -ngl && $6 == 99 && $7 == --port && $8 == 8181 ]]
STUB
"$work/run-local.sh" opencl server --port 8181
echo "HTP, CPU, OpenCL and alternative launcher checks passed"
